//! `WindowsHost`: the real `LocalHost` (design B2.3, B2.6, B2.14). It starts and stops the app's
//! local server, shows the close prompt and opens the servers window. All paths under
//! `%APPDATA%` and `%LOCALAPPDATA%` come from Tauri's `app_config_dir` and `app_log_dir`
//! (the log directory is passed in by `setup`).

use std::path::PathBuf;
use std::sync::Arc;

use crate::exec::{HostContext, LocalHost};
use crate::flow::{AskKind, Event, ShutdownPlan};
use crate::local_server::{self, LocalServer, Timeouts};
use crate::{external, logger, menu, prompt};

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

    /// Runs the plan on one background thread, in order: the app's server, a found database, a
    /// found server. Then the app exits. The window is already hidden.
    fn begin_shutdown(&self, plan: ShutdownPlan, ctx: &HostContext) {
        let server = self.server.clone();
        let app = ctx.app.clone();
        std::thread::spawn(move || {
            if plan.own_server {
                server.stop();
            }
            if let Some(db) = &plan.found_db {
                external::stop_found_database(db);
            }
            if let Some(pid) = plan.found_server {
                external::stop_found_server(pid);
            }
            logger::info("shutdown finished; exiting");
            app.exit(0);
        });
    }

    fn open_servers_window(&self, ctx: &HostContext) {
        menu::open_servers_window(&ctx.app, &ctx.sink);
    }

    fn ask_stop_on_close(&self, kind: AskKind, ctx: &HostContext) {
        let stop = prompt::ask(ctx.main_hwnd, &kind);
        (ctx.sink)(Event::CloseAnswer(stop));
    }
}
