//! Local commands that wait for quota, using the saved snapshot only.
use crate::json::{self, Object, Value};
use crate::obj;
use crate::paths::{atomic_json, data_path, describe_error, random_id};
use crate::schema::instant;
use crate::time::Stamp;
use crate::value::{integer, plain_number, strip, truthy};
use rustix::fs::OFlags;
use rustix::io::{FdFlags, fcntl_setfd};
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const PROVIDERS: [&str; 2] = ["claude", "codex"];
const STATES: [&str; 3] = ["pending", "running", "finished"];
const RESULTS: [&str; 4] = ["succeeded", "failed", "launch-error", "interrupted"];
const MAX_AGE: f64 = 600.0;

/// The usage a job waits for: below a percentage, or a reset (`None`).
fn threshold(condition: &str) -> Option<Option<f64>> {
    if condition == "reset" {
        return Some(None);
    }
    let level = condition.strip_prefix("percent<").filter(|level| !level.starts_with(['0', '+']))?;
    level.parse::<u8>().ok().filter(|level| (1..=100).contains(level)).map(|level| Some(f64::from(level)))
}

pub fn is_condition(text: &str) -> bool {
    threshold(text).is_some()
}

fn user() -> u32 {
    rustix::process::getuid().as_raw()
}

fn denied(message: String) -> io::Error {
    io::Error::new(ErrorKind::PermissionDenied, message)
}

fn create_directory(path: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

fn check_directory(path: &Path, forbidden: u32) -> io::Result<()> {
    let info = path.symlink_metadata()?;
    if info.is_dir() && info.uid() == user() && info.mode() & forbidden == 0 {
        return Ok(());
    }
    Err(denied(format!("Unsafe queue directory: {}", path.file_name().unwrap_or_default().to_string_lossy())))
}

/// The queue folder, after checking that no other user could replace it.
fn queue_directory(create: bool) -> io::Result<PathBuf> {
    let path = std::path::absolute(data_path("queue"))?;
    let home = path.parent().unwrap_or(Path::new("/"));
    let owners = [0, user(), Path::new("/").metadata()?.uid()];
    let mut ancestors: Vec<&Path> = home.ancestors().skip(1).collect();
    ancestors.reverse();
    for ancestor in ancestors {
        if create {
            create_directory(ancestor)?;
        }
        let info = ancestor.symlink_metadata()?;
        let is_shared = info.mode() & 0o022 != 0 && info.mode() & 0o1000 == 0;
        if !info.is_dir() || !owners.contains(&info.uid()) || is_shared {
            let name = ancestor.file_name().map_or("/".into(), |name| name.to_string_lossy());
            return Err(denied(format!("Unsafe queue ancestor: {name}")));
        }
    }
    for (path, forbidden) in [(home, 0o022), (path.as_path(), 0o077)] {
        if create {
            create_directory(path)?;
        }
        check_directory(path, forbidden)?;
    }
    Ok(path)
}

fn is_private(info: &Metadata) -> bool {
    info.is_file() && info.uid() == user() && info.mode() & 0o7777 == 0o600 && info.nlink() == 1
}

fn open_private(path: &Path, options: &mut OpenOptions) -> io::Result<File> {
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = options.read(true).mode(0o600).custom_flags(flags.bits() as i32).open(path)?;
    if is_private(&file.metadata()?) {
        return Ok(file);
    }
    Err(denied(format!("Unsafe queue file: {}", path.file_name().unwrap_or_default().to_string_lossy())))
}

fn open_lock(path: &Path) -> io::Result<File> {
    open_private(path, OpenOptions::new().write(true).create(true).truncate(false))
}

/// The queue state, held until dropped.
struct Jobs {
    path: PathBuf,
    rows: Vec<Object>,
    _lock: File,
}

fn read_private_json(path: &Path) -> io::Result<Value> {
    let mut bytes = Vec::new();
    open_private(path, &mut OpenOptions::new())?.read_to_end(&mut bytes)?;
    json::parse_bytes(&bytes).map_err(|_| io::Error::new(ErrorKind::InvalidData, "Invalid queue state"))
}

fn is_job(job: &Object) -> bool {
    let is_id = |id: &str| id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let is_one_of = |key: &str, names: &[&str]| job.text(key).is_some_and(|text| names.contains(&text));
    let has = |key: &str| job.contains(key);
    let command: Option<Vec<&str>> = job.field("argv").as_array().and_then(|items| items.iter().map(Value::as_str).collect());
    job.text("id").is_some_and(is_id)
        && job.text("when").is_some_and(is_condition)
        && is_one_of("provider", &PROVIDERS)
        && is_one_of("state", &STATES)
        && command.is_some_and(|command| is_command(&command))
        && job.text("cwd").is_some_and(|cwd| cwd.starts_with('/') && !cwd.contains('\0'))
        && has("result")
        && (job.field("result").is_null() || is_one_of("result", &RESULTS))
        && has("exit_code")
        && (job.field("exit_code").is_null() || integer(job.field("exit_code")).is_some())
        && has("reset_at")
        && (job.field("reset_at").is_null() || parse_time(job.field("reset_at")).is_some())
}

fn read_jobs(root: &Path) -> io::Result<Vec<Object>> {
    let value = match read_private_json(&root.join("jobs.json")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };
    let invalid = |message: &str| io::Error::new(ErrorKind::InvalidData, message);
    let items = value.as_array().ok_or_else(|| invalid("Invalid queue state"))?;
    let mut jobs: Vec<Object> = Vec::new();
    for item in items {
        let job = item.as_object().filter(|job| is_job(job) && jobs.iter().all(|other| other.text("id") != job.text("id")));
        jobs.push(job.ok_or_else(|| invalid("Invalid queue entry"))?.clone());
    }
    Ok(jobs)
}

impl Jobs {
    fn open(root: &Path) -> io::Result<Self> {
        let lock = open_lock(&root.join("state.lock"))?;
        lock.lock()?;
        Ok(Self { rows: read_jobs(root)?, path: root.to_owned(), _lock: lock })
    }
    fn save(&self) -> io::Result<()> {
        atomic_json(&self.path.join("jobs.json"), &self.rows.clone().into())?;
        // Persist the rename before dispatch so a crash cannot restore a pending job.
        File::open(&self.path)?.sync_all()
    }
    fn position(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|job| job.text("id") == Some(id))
    }
}

fn parse_time(value: &Value) -> Option<Stamp> {
    instant(&value.as_str()?.into())
}

fn is_command(command: &[&str]) -> bool {
    command.first().is_some_and(|program| !strip(program).is_empty()) && command.iter().all(|part| !part.contains('\0'))
}

fn saved_providers() -> Vec<Value> {
    let snapshot = read_private_json(&data_path("snapshot.json")).unwrap_or_default();
    let is_known = integer(snapshot.field("schema")) == Some(1);
    snapshot.field("providers").as_array().filter(|_| is_known).unwrap_or_default().to_vec()
}

/// A recent, complete reading of the provider's main quota windows.
struct Observation {
    captured: Stamp,
    windows: Vec<(f64, Option<Stamp>)>,
}

fn observe(providers: &[Value], provider: &str, now: Stamp) -> Option<Observation> {
    let record = providers.iter().find(|record| record.text("id") == Some(provider))?;
    let captured = parse_time(record.field("captured_at"))?;
    let is_current = record.text("state") == Some("OK") && !truthy(record.field("stale"));
    if !is_current || !(0.0..=MAX_AGE).contains(&now.since(captured)) {
        return None;
    }
    let mut windows = Vec::new();
    for item in record.field("windows").as_array()? {
        let item = item.as_object()?;
        let is_main = item.get("pool").is_none_or(|pool| pool.text("id") == Some("main"));
        let is_extra = truthy(item.field("hidden_by_default")) && truthy(item.field("raw_label"));
        if !matches!(item.text("kind"), Some("session" | "weekly")) || !is_main || is_extra {
            continue;
        }
        let used = plain_number(item.field("used_percent")).filter(|used| (0.0..=100.0).contains(used))?;
        let reset = match item.field("resets_at") {
            Value::Null => None,
            value => Some(parse_time(value).filter(|reset| *reset > captured)?),
        };
        if truthy(item.field("estimated")) || truthy(item.field("stale")) {
            return None;
        }
        windows.push((used, reset));
    }
    (!windows.is_empty()).then_some(Observation { captured, windows })
}

/// The reset a job waits for: the last one among full windows, otherwise the next one.
fn reset_target(windows: &[(f64, Option<Stamp>)]) -> Option<Stamp> {
    let full: Vec<Option<Stamp>> = windows.iter().filter(|(used, _)| *used == 100.0).map(|(_, reset)| *reset).collect();
    if full.is_empty() {
        return windows.iter().filter_map(|(_, reset)| *reset).min();
    }
    full.into_iter().collect::<Option<Vec<_>>>()?.into_iter().max()
}

/// Whether the job can run now, and the estimated time when it can.
fn eligibility(job: &Object, current: Option<&Observation>, now: Stamp) -> (bool, Option<Stamp>) {
    let Some(Observation { captured, windows }) = current else { return (false, None) };
    let level = job.text("when").and_then(threshold).flatten();
    let is_blocking =
        |(used, reset): &&(f64, Option<Stamp>)| *used >= level.unwrap_or(100.0) || reset.is_some_and(|reset| reset <= now);
    let mut blockers: Vec<Option<Stamp>> = windows.iter().filter(is_blocking).map(|(_, reset)| *reset).collect();
    if level.is_none() {
        let target = parse_time(job.field("reset_at")).or_else(|| reset_target(windows));
        if target.is_none_or(|target| *captured < target) {
            blockers.push(target);
        }
    }
    if blockers.is_empty() {
        return (true, Some(now));
    }
    let latest = blockers.into_iter().collect::<Option<Vec<_>>>().and_then(|resets| resets.into_iter().max());
    (false, latest.filter(|latest| *latest > now))
}

fn new_job(provider: &str, condition: &str, command: &[String]) -> io::Result<Object> {
    let now = Stamp::now();
    let current = if condition == "reset" { observe(&saved_providers(), provider, now) } else { None };
    let target = current.and_then(|current| reset_target(&current.windows));
    let folder = std::env::current_dir()?;
    let folder = folder.to_str().ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Working directory is not valid text"))?;
    Ok(obj! {
        "id" => random_id()?, "argv" => command.iter().map(String::as_str).collect::<Vec<_>>(), "cwd" => folder,
        "provider" => provider, "when" => condition, "reset_at" => target.map(Stamp::iso),
        "state" => "pending", "result" => Value::Null, "exit_code" => Value::Null,
    })
}

/// Jobs with their estimated start times; `summary` omits commands and folders.
pub fn list(summary: bool) -> io::Result<Object> {
    let mut jobs = match queue_directory(false).and_then(|root| read_jobs(&root)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
        result => result?,
    };
    let is_pending = |job: &Object| job.text("state") == Some("pending");
    let now = Stamp::now();
    let providers = if jobs.iter().any(is_pending) { saved_providers() } else { Vec::new() };
    for job in &mut jobs {
        let current = observe(&providers, job.text("provider").unwrap_or_default(), now).filter(|_| is_pending(job));
        let next = eligibility(job, current.as_ref(), now).1;
        job.set("next_at", next.map(Stamp::iso));
    }
    let count = |state: &&str| jobs.iter().filter(|job| job.text("state") == Some(state)).count() as i64;
    let counts: Object = STATES.iter().map(|state| ((*state).to_owned(), count(state).into())).collect();
    let next = jobs.iter().filter_map(|job| job.text("next_at")).min().map(str::to_owned);
    if summary {
        let fields = ["id", "provider", "state", "result", "exit_code", "next_at"];
        let short = |job: &Object| -> Object { fields.iter().map(|key| ((*key).to_owned(), job.field(key).clone())).collect() };
        jobs = jobs.iter().map(short).collect();
    }
    Ok(obj! { "counts" => counts, "next_at" => next, "jobs" => jobs })
}

pub fn is_runnable(command: &[String]) -> bool {
    is_command(&command.iter().map(String::as_str).collect::<Vec<_>>())
}

/// Add a job and return its identifier.
pub fn add(provider: &str, condition: &str, command: &[String]) -> io::Result<String> {
    let mut jobs = Jobs::open(&queue_directory(true)?)?;
    let job = new_job(provider, condition, command)?;
    let id = job.text("id").unwrap_or_default().to_owned();
    jobs.rows.push(job);
    jobs.save()?;
    Ok(id)
}

pub fn remove(id: &str) -> io::Result<()> {
    let mut jobs = Jobs::open(&queue_directory(true)?)?;
    let index = jobs.position(id).filter(|index| jobs.rows[*index].text("state") != Some("running"));
    let missing = || io::Error::new(ErrorKind::InvalidInput, "Only an existing pending or finished job can be removed");
    jobs.rows.remove(index.ok_or_else(missing)?);
    jobs.save()
}

fn set_outcome(job: &mut Object, result: &str, exit_code: Option<i32>) {
    job.set("state", "finished");
    job.set("result", result);
    job.set("exit_code", exit_code.map(i64::from));
}

fn finish(root: &Path, id: &str, result: &str, exit_code: Option<i32>) -> io::Result<()> {
    let mut jobs = Jobs::open(root)?;
    if let Some(index) = jobs.position(id) {
        set_outcome(&mut jobs.rows[index], result, exit_code);
    }
    jobs.save()
}

/// Mark jobs whose worker died, then list the waiting ones.
fn recover(root: &Path) -> io::Result<Vec<String>> {
    let mut jobs = Jobs::open(root)?;
    let mut is_changed = false;
    for job in jobs.rows.iter_mut().filter(|job| job.text("state") == Some("running")) {
        set_outcome(job, "interrupted", None);
        is_changed = true;
    }
    if is_changed {
        jobs.save()?;
    }
    let pending = jobs.rows.iter().filter(|job| job.text("state") == Some("pending"));
    Ok(pending.filter_map(|job| job.text("id")).map(str::to_owned).collect())
}

/// Mark the job as running when it is eligible now.
fn claim(root: &Path, id: &str) -> io::Result<Option<Object>> {
    let mut jobs = Jobs::open(root)?;
    let index = jobs.position(id).filter(|index| jobs.rows[*index].text("state") == Some("pending"));
    let Some(index) = index else { return Ok(None) };
    let job = &mut jobs.rows[index];
    let now = Stamp::now();
    let current = observe(&saved_providers(), job.text("provider").unwrap_or_default(), now);
    let (is_ready, _) = eligibility(job, current.as_ref(), now);
    let needs_target = job.text("when") == Some("reset") && job.field("reset_at").is_null();
    let target = current.filter(|_| needs_target).and_then(|current| reset_target(&current.windows));
    if let Some(target) = target {
        job.set("reset_at", target.iso());
    }
    if is_ready {
        job.set("state", "running");
    }
    let job = job.clone();
    if is_ready || target.is_some() {
        jobs.save()?;
    }
    Ok(is_ready.then_some(job))
}

fn folder_problem(folder: &str) -> Option<String> {
    let info = match fs::symlink_metadata(folder) {
        Ok(info) => info,
        Err(error) => {
            return Some(format!("working directory unavailable (errno {})", error.raw_os_error().unwrap_or_default()));
        }
    };
    let problem = if !info.is_dir() {
        "working directory is not a directory or is a symbolic link"
    } else if info.uid() != user() {
        "working directory belongs to another user"
    } else if info.mode() & 0o022 != 0 {
        "working directory is writable by group or others"
    } else {
        return None;
    };
    Some(problem.to_owned())
}

fn execute(root: &Path, job: &Object, worker: &File) -> io::Result<()> {
    let id = job.text("id").unwrap_or_default();
    let folder = job.text("cwd").unwrap_or_default();
    if let Some(problem) = folder_problem(folder) {
        eprintln!("Queue job {id} could not start: {problem}.");
        return finish(root, id, "launch-error", None);
    }
    let command: Vec<&str> = job.field("argv").as_array().unwrap_or_default().iter().filter_map(Value::as_str).collect();
    // The command inherits the lock, which keeps the worker exclusive if this process dies.
    fcntl_setfd(worker, FdFlags::empty())?;
    let child = Command::new(command[0]).args(&command[1..]).current_dir(folder).stdin(Stdio::null()).spawn();
    fcntl_setfd(worker, FdFlags::CLOEXEC)?;
    match child {
        Err(error) => {
            eprintln!("Queue job {id} could not start (errno {}).", error.raw_os_error().unwrap_or_default());
            finish(root, id, "launch-error", None)
        }
        Ok(mut child) => {
            child.wait()?;
            let code = crate::process::exit_code(&mut child)?.unwrap_or_default();
            finish(root, id, if code == 0 { "succeeded" } else { "failed" }, Some(code))
        }
    }
}

/// Run every eligible job; only one worker runs at a time.
pub fn run_due() -> io::Result<()> {
    let root = queue_directory(true)?;
    let worker = open_lock(&root.join("worker.lock"))?;
    match worker.try_lock() {
        Err(TryLockError::WouldBlock) => return Ok(()),
        Err(TryLockError::Error(error)) => return Err(error),
        Ok(()) => {}
    }
    for id in recover(&root)? {
        if let Some(job) = claim(&root, &id)? {
            execute(&root, &job, &worker)?;
        }
    }
    Ok(())
}

pub fn describe(error: &io::Error) -> String {
    describe_error(error, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_documented_conditions() {
        assert_eq!(threshold("reset"), Some(None));
        assert_eq!(threshold("percent<80"), Some(Some(80.0)));
        assert_eq!(threshold("percent<100"), Some(Some(100.0)));
        for text in ["percent<0", "percent<080", "percent<101", "percent<+5", "percent<", "percent>5", "Reset"] {
            assert_eq!(threshold(text), None, "{text}");
        }
    }

    #[test]
    fn waits_for_every_full_window() {
        let stamp = |text: &str| Stamp::parse(text);
        let (early, late) = (stamp("2026-01-01T10:00:00Z"), stamp("2026-01-04T10:00:00Z"));
        assert_eq!(reset_target(&[(100.0, early), (100.0, late)]), late);
        assert_eq!(reset_target(&[(100.0, None), (100.0, late)]), None);
        assert_eq!(reset_target(&[(40.0, early), (30.0, late)]), early);
    }
}
