//! `WindowsHost`: the real `LocalHost` (design B2.3, B2.6). It starts, stops or detaches the
//! app's local server and opens the servers window. Paths under `%APPDATA%` and `%LOCALAPPDATA%`
//! come from Tauri's `app_config_dir` and `app_log_dir` (the log directory is passed in by
//! `setup`).

use std::path::PathBuf;
use std::sync::Arc;

use crate::exec::{HostContext, LocalHost};
use crate::flow::{Event, ShutdownPlan};
use crate::local_server::{self, LocalServer, Timeouts};
use crate::{logger, menu};

pub struct WindowsHost {
    root: PathBuf,
    server: Arc<LocalServer>,
}

impl WindowsHost {
    /// `root` is the repo root (`local_server::repo_root()`); `log_dir` is Tauri's `app_log_dir`.
    pub fn new(root: PathBuf, log_dir: PathBuf) -> Self {
        WindowsHost { root, server: Arc::new(LocalServer::new(log_dir, Timeouts::default())) }
    }
}

/// The `desktop.log` line for a shutdown plan. It names the `stopLocalOnClose` value the plan
/// came from, so a log alone shows why the app's server was stopped or left running.
pub fn describe_plan(plan: ShutdownPlan) -> &'static str {
    if plan.stop_own_server {
        "closing: stopping the local server the app started (stopLocalOnClose is on)"
    } else if plan.detach_own_server {
        "closing: leaving the local server the app started running (stopLocalOnClose is off)"
    } else {
        "closing: no local server of the app to stop"
    }
}

/// The shutdown thread's work (design B2.3, decision 20): stop the app's server, or let it
/// outlive the app, and only then call `exit`. `stop` returns after the launcher has exited and
/// the job has drained, so when `exit` runs no process of a stopped server is left. A server or
/// database the app found running is never part of a plan.
pub fn run_shutdown(server: &LocalServer, plan: ShutdownPlan, exit: impl FnOnce()) {
    if plan.stop_own_server {
        server.stop();
    } else if plan.detach_own_server {
        server.detach();
    }
    logger::info("shutdown finished; exiting");
    exit();
}

impl LocalHost for WindowsHost {
    fn spawn_local(&self, ctx: &HostContext) -> Vec<Event> {
        let command = match local_server::launcher_command(&self.root) {
            Ok(command) => command,
            Err(reason) => return vec![Event::LocalFailed(reason, Vec::new())],
        };
        match self.server.start(command, ctx.sink.clone()) {
            Ok(()) => Vec::new(),
            Err(reason) => vec![Event::LocalFailed(reason, Vec::new())],
        }
    }

    /// Runs the plan on one background thread: stop the app's server, or let it outlive the app.
    /// Then the app exits. The window is already hidden. A server or database the app found
    /// running is never touched (decision 20).
    fn begin_shutdown(&self, plan: ShutdownPlan, ctx: &HostContext) {
        let server = self.server.clone();
        let app = ctx.app.clone();
        logger::info(describe_plan(plan));
        std::thread::spawn(move || run_shutdown(&server, plan, move || app.exit(0)));
    }

    fn open_servers_window(&self, ctx: &HostContext) {
        menu::open_servers_window(&ctx.app, &ctx.sink);
    }
}
