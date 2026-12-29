//! The app's own local server process (design B2.3, R3-2, R3-8): spawn, launcher messages,
//! readiness, log file, graceful and forced stop, detach, exit watch.
//!
//! The launcher's stdout and stderr go straight to `local-server.log`, not through pipes, so the
//! server can keep running after the app exits (decision 21, "stop on close" off) without
//! writing to a dead pipe. The app reads the same file to see the ready line.
//!
//! One `Session` per spawned launcher. Three kinds of thread serve it: a tailer that follows the
//! log file, a waiter that owns the `Child`, and a supervisor that turns what happened into
//! events. They share one mutex and condvar. `stop()` may be called from another thread at any
//! time and is safe to call more than once.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;
use url::Url;

use crate::exec::EventSink;
use crate::flow::Event;
use crate::job::{self, Job};
use crate::{external, logger, probe, proc};

pub const READY_PREFIX: &str = "@@paperclip-desktop:ready ";
pub const FOUND_PREFIX: &str = "@@paperclip-desktop:found ";
/// Written to the launcher's stdin before it is closed, so the launcher ignores the end of stdin
/// and keeps the server running (decision 21).
pub const DETACH_COMMAND: &str = "detach";

/// Ready or found line: 10 min from spawn (a first run includes onboarding, builds, initdb).
pub const READY_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Health confirmation after the ready or found line.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(30);
pub const HEALTH_INTERVAL: Duration = Duration::from_millis(500);
/// Graceful stop of the app's server, from the stop request or from the ready line.
pub const GRACEFUL_STOP: Duration = Duration::from_secs(90);
/// Remaining job processes after node exits.
pub const JOB_DRAIN: Duration = Duration::from_secs(5);
/// Lines kept for the Details disclosure.
pub const RING_LINES: usize = 50;
/// How long the waiter lets the tailer finish after node exits, so a ready line still in the
/// log file is not lost.
const TAIL_GRACE: Duration = Duration::from_secs(1);
/// How often the tailer looks for new output.
const TAIL_INTERVAL: Duration = Duration::from_millis(100);
/// Extra wait for the job to empty after `TerminateJobObject`.
const TERMINATE_SETTLE: Duration = Duration::from_secs(2);

pub const MSG_NODE_MISSING: &str = "Node.js isn't installed or isn't on PATH.";
pub const MSG_STOPPED_DURING_STARTUP: &str = "It stopped during startup.";
pub const MSG_START_TIMEOUT: &str = "It didn't finish starting in 10 minutes.";
pub const MSG_FOUND_UNHEALTHY: &str = "A local server is already running but isn't responding.";

/// The timeouts above, overridable so tests can use short ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    pub ready: Duration,
    pub health: Duration,
    pub health_interval: Duration,
    pub graceful: Duration,
    pub drain: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            ready: READY_TIMEOUT,
            health: HEALTH_TIMEOUT,
            health_interval: HEALTH_INTERVAL,
            graceful: GRACEFUL_STOP,
            drain: JOB_DRAIN,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Pure helpers

/// A message the launcher prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherMsg {
    Ready { url: String },
    Found { url: String, pid: u32 },
}

fn http_url(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let url = Url::parse(text).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|host| !host.is_empty()))
        .then(|| text.to_string())
}

fn valid_pid(value: &Value) -> Option<u32> {
    let pid = value.as_u64()?;
    (1..=u64::from(u32::MAX)).contains(&pid).then_some(pid as u32)
}

/// Parses one launcher line. Only the two prefixes with valid JSON, an http(s) URL and (for a
/// found server) a pid in `1..=u32::MAX` count; anything else is ordinary output (`None`).
pub fn parse_launcher_line(line: &str) -> Option<LauncherMsg> {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(rest) = line.strip_prefix(READY_PREFIX) {
        let value: Value = serde_json::from_str(rest).ok()?;
        let object = value.as_object()?;
        return Some(LauncherMsg::Ready { url: http_url(object.get("url")?)? });
    }
    if let Some(rest) = line.strip_prefix(FOUND_PREFIX) {
        let value: Value = serde_json::from_str(rest).ok()?;
        let object = value.as_object()?;
        return Some(LauncherMsg::Found { url: http_url(object.get("url")?)?, pid: valid_pid(object.get("pid")?)? });
    }
    None
}

/// The last `cap` non-empty output lines.
#[derive(Debug, Clone)]
pub struct Ring {
    cap: usize,
    lines: VecDeque<String>,
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Ring { cap, lines: VecDeque::new() }
    }

    /// Adds a line (without its line ending). Blank lines are skipped.
    pub fn push(&mut self, line: &str) {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            return;
        }
        if self.lines.len() == self.cap {
            self.lines.pop_front();
        }
        self.lines.push_back(line.to_string());
    }

    pub fn tail(&self) -> Vec<String> {
        self.lines.iter().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// When a graceful stop must give up (design B2.3). With a ready line (or found line): 90 s after
/// the later of the stop request and the ready line. Without one: the ready bound from spawn, so
/// initdb and migrations are not hard-killed.
pub fn graceful_deadline(stop_at: Instant, ready_at: Option<Instant>, spawn_at: Instant) -> Instant {
    graceful_deadline_with(&Timeouts::default(), stop_at, ready_at, spawn_at)
}

pub fn graceful_deadline_with(
    timeouts: &Timeouts,
    stop_at: Instant,
    ready_at: Option<Instant>,
    spawn_at: Instant,
) -> Instant {
    match ready_at {
        Some(ready_at) => stop_at.max(ready_at) + timeouts.graceful,
        None => spawn_at + timeouts.ready,
    }
}

/// The port the app's own local server asks for (decision 24). The server's `PORT` variable wins
/// over the instance config's `server.port` (`server/src/config.ts`), so setting it here changes
/// nothing upstream: Paperclip's own default (3100) stays for `pnpm dev` and the CLI. When the
/// port is busy the server picks the next free one, and an already-running server on any port is
/// still found through `runtime-info.json`.
pub const LOCAL_SERVER_PORT: u16 = 3742;

/// The child's environment changes: remove `PAPERCLIP_API_URL` (the server would report it as
/// its own URL, R3-8), set `PAPERCLIP_OPEN_ON_LISTEN=false` (no browser tab, R3-8) and set
/// `PORT=3742` (decision 24, replacing any inherited `PORT`). Everything else is inherited.
/// Names match case-insensitively, as on Windows. Returns `(removals, overrides)`.
pub fn child_env(parent_env: &[(String, String)]) -> (Vec<String>, Vec<(String, String)>) {
    let mut removals: Vec<String> = parent_env
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("PAPERCLIP_API_URL"))
        .map(|(key, _)| key.clone())
        .collect();
    if removals.is_empty() {
        removals.push("PAPERCLIP_API_URL".to_string());
    }
    let overrides = vec![
        ("PAPERCLIP_OPEN_ON_LISTEN".to_string(), "false".to_string()),
        ("PORT".to_string(), LOCAL_SERVER_PORT.to_string()),
    ];
    (removals, overrides)
}

/// The repo root: two levels above `CARGO_MANIFEST_DIR` (`desktop/src-tauri`). Deliberately not
/// canonicalized, which would yield `\\?\` paths that break Node file URLs.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
}

/// Files the launcher needs, relative to the repo root.
pub const PREFLIGHT_FILES: [&str; 5] = [
    "cli/src/commands/run.ts",
    "cli/src/runtime-info.ts",
    "server/src/config.ts",
    "server/node_modules/tsx/dist/loader.mjs",
    "desktop/local-server/launch.mjs",
];

/// The first missing launcher file under `root`, if any.
pub fn preflight(root: &Path) -> Result<(), PathBuf> {
    for relative in PREFLIGHT_FILES {
        let path = root.join(relative);
        if !path.is_file() {
            return Err(path);
        }
    }
    Ok(())
}

/// The command that starts the launcher:
/// `node --import <loader URL> <root>\desktop\local-server\launch.mjs <root>`, cwd `root`, hidden
/// window, with the child environment of `child_env`. Err is the `LocalFailed` reason.
pub fn launcher_command(root: &Path) -> Result<Command, String> {
    if let Err(missing) = preflight(root) {
        logger::error(format!("local server preflight failed: {} is missing", missing.display()));
        return Err(format!("Run pnpm install in {}, then try again.", root.display()));
    }
    let loader = Url::from_file_path(root.join("server/node_modules/tsx/dist/loader.mjs")).map_err(|()| {
        logger::error(format!("cannot make a file URL for the tsx loader under {}", root.display()));
        MSG_STOPPED_DURING_STARTUP.to_string()
    })?;
    let mut command = proc::hidden_command("node");
    command
        .arg("--import")
        .arg(loader.as_str())
        .arg(root.join("desktop").join("local-server").join("launch.mjs"))
        .arg(root)
        .current_dir(root);
    let parent: Vec<(String, String)> = std::env::vars_os()
        .map(|(key, value)| (key.to_string_lossy().into_owned(), value.to_string_lossy().into_owned()))
        .collect();
    let (removals, overrides) = child_env(&parent);
    for key in removals {
        command.env_remove(key);
    }
    for (key, value) in overrides {
        command.env(key, value);
    }
    Ok(command)
}

/// Best-effort path of the default instance's data directory, for the interrupted-setup warning.
fn instance_dir_hint() -> PathBuf {
    let home = std::env::var_os("PAPERCLIP_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|home| PathBuf::from(home).join(".paperclip"))
        })
        .unwrap_or_else(|| PathBuf::from(".paperclip"));
    let instance = std::env::var("PAPERCLIP_INSTANCE_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "default".to_string());
    home.join("instances").join(instance)
}

// ---------------------------------------------------------------------------------------------
// Log file

/// The three handles on `<log_dir>\local-server.log`: stdout and stderr of the launcher (one
/// shared file object, so their output interleaves in order) and the tailer's read handle.
struct LogFiles {
    out: File,
    err: File,
    tail: File,
}

/// Creates `local-server.log`; the previous run is kept as `local-server.previous.log`.
fn open_log(dir: &Path) -> std::io::Result<LogFiles> {
    fs::create_dir_all(dir)?;
    let current = dir.join("local-server.log");
    if current.exists() {
        if let Err(err) = fs::rename(&current, dir.join("local-server.previous.log")) {
            logger::warn(format!("could not keep the previous local server log: {err}"));
        }
    }
    let out = File::create(&current)?;
    let err = out.try_clone()?;
    let tail = File::open(&current)?;
    Ok(LogFiles { out, err, tail })
}

// ---------------------------------------------------------------------------------------------
// Session

struct St {
    spawn_at: Instant,
    /// When the ready or found line arrived.
    ready_at: Option<Instant>,
    stop_at: Option<Instant>,
    /// The first launcher message, until the supervisor takes it.
    msg: Option<LauncherMsg>,
    /// Node exited (and its output was drained): the exit code.
    exit: Option<Option<i32>>,
    /// The waiter saw node exit. The tailer then reads what is left and stops.
    child_exited: bool,
    /// The tailer has read everything node wrote.
    tail_done: bool,
    ring: Ring,
}

struct Session {
    pid: u32,
    job: Option<Job>,
    stdin: Mutex<Option<ChildStdin>>,
    st: Mutex<St>,
    cv: Condvar,
    timeouts: Timeouts,
}

enum Health {
    Healthy,
    Unhealthy,
    NodeExited,
    StopRequested,
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stop_requested(&self) -> bool {
        self.lock().stop_at.is_some()
    }

    fn details(&self) -> Vec<String> {
        self.lock().ring.tail()
    }

    /// Closes the launcher's stdin (its graceful stop signal) and records the request.
    fn request_stop(&self) {
        {
            let mut st = self.lock();
            if st.stop_at.is_none() {
                st.stop_at = Some(Instant::now());
            }
        }
        drop(self.stdin.lock().unwrap_or_else(PoisonError::into_inner).take());
        self.cv.notify_all();
    }

    /// Waits until node has exited. `false` when `deadline` passes first.
    fn wait_exit(&self, deadline: Option<Instant>) -> bool {
        let mut st = self.lock();
        loop {
            if st.exit.is_some() {
                return true;
            }
            let timeout = match deadline {
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return false;
                    }
                    deadline - now
                }
                None => Duration::from_secs(3600),
            };
            st = self.cv.wait_timeout(st, timeout).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Kills the whole tree: the job, or `taskkill /F /T` when there is no job.
    fn force_terminate(&self) {
        match &self.job {
            Some(job) => job.terminate(),
            None => {
                if let Err(err) = job::force_kill_tree(self.pid) {
                    logger::error(format!("forced stop of local server {} failed: {err}", self.pid));
                }
            }
        }
    }

    /// After node exited: waits up to the drain bound for the job to empty, then terminates what
    /// is left with a warning.
    fn drain(&self) {
        let Some(job) = &self.job else {
            return;
        };
        let deadline = Instant::now() + self.timeouts.drain;
        loop {
            match job.active_processes() {
                Some(0) => return,
                None => {
                    logger::warn("could not read the job's process count; assuming it is empty");
                    return;
                }
                Some(remaining) => {
                    if Instant::now() >= deadline {
                        logger::warn(format!(
                            "{remaining} process(es) still in the local server job after {} s; terminating them",
                            self.timeouts.drain.as_secs_f32()
                        ));
                        job.terminate();
                        let settle = Instant::now() + TERMINATE_SETTLE;
                        while job.active_processes().is_some_and(|count| count > 0) && Instant::now() < settle {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The stop sequence of design B2.3: close stdin, wait for node by the graceful deadline,
    /// terminate the job when it passes, then drain.
    fn stop(&self) {
        self.request_stop();
        let timed_out = {
            let mut st = self.lock();
            loop {
                if st.exit.is_some() {
                    break false;
                }
                let stop_at = st.stop_at.unwrap_or_else(Instant::now);
                let deadline = graceful_deadline_with(&self.timeouts, stop_at, st.ready_at, st.spawn_at);
                let now = Instant::now();
                if now >= deadline {
                    break true;
                }
                st = self.cv.wait_timeout(st, deadline - now).unwrap_or_else(PoisonError::into_inner).0;
            }
        };
        if timed_out {
            let had_ready = self.lock().ready_at.is_some();
            logger::warn("the local server did not stop in time; terminating its processes");
            if !had_ready {
                logger::warn(format!(
                    "no ready line was seen, so first-run setup may have been interrupted; check {}",
                    instance_dir_hint().display()
                ));
            }
            self.force_terminate();
            self.wait_exit(Some(Instant::now() + self.timeouts.drain));
        }
        self.drain();
    }

    /// Sleeps up to `interval`, waking early when a stop is requested or (for the app's own
    /// server) node exits.
    fn pause(&self, interval: Duration, wake_on_exit: bool) {
        let st = self.lock();
        let _ = self
            .cv
            .wait_timeout_while(st, interval, |st| st.stop_at.is_none() && !(wake_on_exit && st.exit.is_some()))
            .unwrap_or_else(PoisonError::into_inner);
    }

    /// Polls `<url>/api/health` every interval for up to the health timeout.
    fn confirm_health(&self, url: &str, own_server: bool) -> Health {
        let deadline = Instant::now() + self.timeouts.health;
        loop {
            if self.stop_requested() {
                return Health::StopRequested;
            }
            if own_server && self.lock().exit.is_some() {
                return Health::NodeExited;
            }
            if tauri::async_runtime::block_on(probe::check(url)).is_reachable() {
                return Health::Healthy;
            }
            if Instant::now() >= deadline {
                return Health::Unhealthy;
            }
            self.pause(self.timeouts.health_interval, own_server);
        }
    }

    /// Lets the server outlive the app: tells the launcher to ignore the end of its stdin, then
    /// stops the job from killing its processes when the app exits (decision 21).
    fn detach(&self) {
        {
            let mut guard = self.stdin.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(stdin) = guard.as_mut() {
                if let Err(err) = writeln!(stdin, "{DETACH_COMMAND}").and_then(|()| stdin.flush()) {
                    logger::warn(format!("could not tell the local server launcher to detach: {err}"));
                }
            }
            drop(guard.take());
        }
        if let Some(job) = &self.job {
            if let Err(err) = job.release() {
                logger::error(format!("could not detach the local server from its job: {err}"));
            }
        }
    }
}

fn fail(session: &Session, sink: &EventSink, reason: &str) {
    sink(Event::LocalFailed(reason.to_string(), session.details()));
}

/// Records one output line: the details ring, and the first launcher message.
fn on_line(session: &Session, line: &str) {
    let mut st = session.lock();
    st.ring.push(line);
    if st.ready_at.is_none() {
        if let Some(message) = parse_launcher_line(line) {
            st.ready_at = Some(Instant::now());
            st.msg = Some(message);
            session.cv.notify_all();
        }
    }
}

/// Follows the log file. Once node has exited it reads what is left and stops.
fn spawn_tailer(session: Arc<Session>, mut file: File) {
    std::thread::spawn(move || {
        let mut pending: Vec<u8> = Vec::new();
        let mut chunk = vec![0u8; 16 * 1024];
        loop {
            // Read the flag first, so output written before node exited is seen by the last pass.
            let exited = session.lock().child_exited;
            let mut read_any = false;
            loop {
                match file.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        read_any = true;
                        pending.extend_from_slice(&chunk[..count]);
                    }
                }
            }
            while let Some(newline) = pending.iter().position(|byte| *byte == b'\n') {
                let rest = pending.split_off(newline + 1);
                let text = String::from_utf8_lossy(&pending).into_owned();
                pending = rest;
                on_line(&session, text.trim_end_matches(['\r', '\n']));
            }
            if exited {
                if !pending.is_empty() {
                    let text = String::from_utf8_lossy(&pending).into_owned();
                    on_line(&session, text.trim_end_matches(['\r', '\n']));
                }
                break;
            }
            if !read_any {
                let st = session.lock();
                let _ = session
                    .cv
                    .wait_timeout_while(st, TAIL_INTERVAL, |st| !st.child_exited)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
        session.lock().tail_done = true;
        session.cv.notify_all();
    });
}

fn spawn_waiter(session: Arc<Session>, mut child: Child) {
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|status| status.code());
        session.lock().child_exited = true;
        session.cv.notify_all();
        let st = session.lock();
        let (mut st, _) = session
            .cv
            .wait_timeout_while(st, TAIL_GRACE, |st| !st.tail_done)
            .unwrap_or_else(PoisonError::into_inner);
        st.exit = Some(code);
        drop(st);
        session.cv.notify_all();
    });
}

/// Turns what the session does into events (design B2.3, R3-2). For the app's own server
/// `LocalFailed` is sent only after node has exited and the job has drained, so the model's
/// `Starting` state keeps a second start from being spawned on top of it.
fn supervise(session: Arc<Session>, sink: EventSink) {
    enum First {
        Message(LauncherMsg),
        Exited,
        TimedOut,
    }
    let first = {
        let mut st = session.lock();
        loop {
            if let Some(message) = st.msg.take() {
                break First::Message(message);
            }
            if st.exit.is_some() {
                break First::Exited;
            }
            let deadline = st.spawn_at + session.timeouts.ready;
            let now = Instant::now();
            if now >= deadline {
                break First::TimedOut;
            }
            st = session.cv.wait_timeout(st, deadline - now).unwrap_or_else(PoisonError::into_inner).0;
        }
    };
    match first {
        First::Exited => {
            let code = session.lock().exit.flatten();
            logger::error(format!("the local server exited before it was ready (exit code {code:?})"));
            session.drain();
            if !session.stop_requested() {
                fail(&session, &sink, MSG_STOPPED_DURING_STARTUP);
            }
        }
        First::TimedOut => {
            logger::error("the local server did not report ready in time; terminating it");
            session.force_terminate();
            session.wait_exit(Some(Instant::now() + session.timeouts.drain));
            session.drain();
            if !session.stop_requested() {
                fail(&session, &sink, MSG_START_TIMEOUT);
            }
        }
        First::Message(message) => on_message(&session, &sink, message),
    }
}

fn on_message(session: &Arc<Session>, sink: &EventSink, message: LauncherMsg) {
    let (url, found_pid) = match message {
        LauncherMsg::Ready { url } => (url, None),
        LauncherMsg::Found { url, pid } => (url, Some(pid)),
    };
    let own_server = found_pid.is_none();
    match session.confirm_health(&url, own_server) {
        // `stop()` is already doing the work; nothing is reported.
        Health::StopRequested => {}
        Health::NodeExited => {
            let code = session.lock().exit.flatten();
            logger::error(format!(
                "the local server exited before it answered {} (exit code {code:?})",
                logger::origin_of(&url)
            ));
            session.drain();
            fail(session, sink, MSG_STOPPED_DURING_STARTUP);
        }
        Health::Unhealthy => {
            logger::error(format!("{} did not become healthy in time", logger::origin_of(&url)));
            if own_server {
                session.stop();
                fail(session, sink, MSG_STOPPED_DURING_STARTUP);
            } else {
                session.wait_exit(Some(Instant::now() + session.timeouts.drain));
                session.drain();
                fail(session, sink, MSG_FOUND_UNHEALTHY);
            }
        }
        Health::Healthy => match found_pid {
            Some(pid) => {
                sink(Event::LocalFound { url, pid });
                external::watch_exit(pid, sink.clone());
                // The launcher exits 0 right after a found line. Its job is not used again.
                if !session.wait_exit(Some(Instant::now() + session.timeouts.drain)) {
                    session.force_terminate();
                }
                session.drain();
            }
            None => {
                logger::info(format!("local server ready at {}", logger::origin_of(&url)));
                sink(Event::LocalReady { url });
                session.wait_exit(None);
                if session.stop_requested() {
                    return;
                }
                let code = session.lock().exit.flatten();
                logger::error(format!("the local server exited unexpectedly (exit code {code:?})"));
                // Typically an orphaned postmaster; a fresh job is created by the next start.
                if let Some(job) = &session.job {
                    job.terminate();
                }
                session.drain();
                sink(Event::LocalExited(code));
            }
        },
    }
}

// ---------------------------------------------------------------------------------------------
// Public handle

/// The app's own local server. At most one session is active (invariant I1, enforced by the
/// reducer, which only spawns from `Stopped` or `Failed`).
pub struct LocalServer {
    timeouts: Timeouts,
    log_dir: PathBuf,
    current: Mutex<Option<Arc<Session>>>,
}

impl LocalServer {
    pub fn new(log_dir: PathBuf, timeouts: Timeouts) -> Self {
        LocalServer { timeouts, log_dir, current: Mutex::new(None) }
    }

    /// Spawns `command` (stdio is set here: a stdin pipe, stdout and stderr into the log file),
    /// puts it in a fresh job and starts the threads that report what happens through `sink`.
    /// Err is the `LocalFailed` reason; nothing was spawned then.
    pub fn start(&self, mut command: Command, sink: EventSink) -> Result<(), String> {
        let log = open_log(&self.log_dir).map_err(|err| {
            logger::error(format!("could not open the local server log in {}: {err}", self.log_dir.display()));
            MSG_STOPPED_DURING_STARTUP.to_string()
        })?;
        command.stdin(Stdio::piped()).stdout(Stdio::from(log.out)).stderr(Stdio::from(log.err));
        let spawn_at = Instant::now();
        let mut child = command.spawn().map_err(|err| {
            logger::error(format!("could not start the local server: {err}"));
            if err.kind() == ErrorKind::NotFound {
                MSG_NODE_MISSING.to_string()
            } else {
                MSG_STOPPED_DURING_STARTUP.to_string()
            }
        })?;
        let pid = child.id();
        // Node boots for hundreds of milliseconds before it can spawn anything, so assigning the
        // job right after spawn does not race in practice.
        let job = match Job::new() {
            Ok(job) => match job.assign(&child) {
                Ok(()) => Some(job),
                Err(err) => {
                    logger::error(format!("could not put the local server in a job: {err}"));
                    None
                }
            },
            Err(err) => {
                logger::error(format!("could not create the local server job: {err}"));
                None
            }
        };
        let stdin = child.stdin.take();
        let session = Arc::new(Session {
            pid,
            job,
            stdin: Mutex::new(stdin),
            st: Mutex::new(St {
                spawn_at,
                ready_at: None,
                stop_at: None,
                msg: None,
                exit: None,
                child_exited: false,
                tail_done: false,
                ring: Ring::new(RING_LINES),
            }),
            cv: Condvar::new(),
            timeouts: self.timeouts,
        });
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = Some(session.clone());
        spawn_tailer(session.clone(), log.tail);
        spawn_waiter(session.clone(), child);
        std::thread::spawn(move || supervise(session, sink));
        Ok(())
    }

    /// Stops the app's server and returns when node has exited and the job has drained (or the
    /// graceful deadline passed and the job was terminated). Does nothing when none was started.
    pub fn stop(&self) {
        let session = self.current.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(session) = session {
            session.stop();
        }
    }

    /// Lets the app's server keep running after the app exits: the launcher ignores the end of
    /// its stdin and the job no longer kills it. Does nothing when none was started.
    pub fn detach(&self) {
        let session = self.current.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(session) = session {
            session.detach();
        }
    }

    /// The launcher's process id, while a session exists.
    pub fn pid(&self) -> Option<u32> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|session| session.pid)
    }
}
