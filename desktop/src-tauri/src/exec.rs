//! `TauriExec`: runs the reducer's effects against Tauri (design B2.4, B2.10).
//!
//! Immediate effects run under the model lock, so they only call non-blocking Tauri APIs
//! (`navigate`, `hide`, `close`, `set_focus`, `AppHandle::exit`), start tokio tasks or touch
//! the history. The main window and `shell_url` are captured once in `setup` (invariant I8).
//! The process side lives behind the `LocalHost` seam (`host::WindowsHost`).

use std::sync::{Arc, OnceLock};

use tauri::{AppHandle, Manager, WebviewWindow};
use url::Url;

use crate::flow::{AskKind, Effect, Event, Model, ShutdownPlan, Target};
use crate::shell::Exec;
use crate::{logger, probe};

/// Feeds events from background work back into `Shell::dispatch`.
pub type EventSink = Arc<dyn Fn(Event) + Send + Sync>;

/// What a `LocalHost` needs to do its work and report back.
#[derive(Clone)]
pub struct HostContext {
    pub app: AppHandle,
    pub sink: EventSink,
    /// The main window's HWND, captured in `setup` (0 when unavailable).
    pub main_hwnd: isize,
}

/// The seam for everything that spawns or stops processes and shows native prompts.
pub trait LocalHost: Send + Sync + 'static {
    /// `SpawnLocal` (immediate, under the lock). Must not block. Synchronous failures come back
    /// as events, for example `LocalFailed`; later events go through `ctx.sink`.
    fn spawn_local(&self, ctx: &HostContext) -> Vec<Event>;

    /// `BeginShutdown` (immediate). Runs the plan on its own thread and ends with
    /// `ctx.app.exit(0)`.
    fn begin_shutdown(&self, plan: ShutdownPlan, ctx: &HostContext);

    /// `OpenServersWindow` (deferred). Reports `ServersWindowOpened` or `ServersWindowClosed`.
    fn open_servers_window(&self, ctx: &HostContext);

    /// `AskStopOnClose` (deferred). Reports `CloseAnswer`.
    fn ask_stop_on_close(&self, kind: AskKind, ctx: &HostContext);
}

pub struct TauriExec {
    app: AppHandle,
    main: WebviewWindow,
    shell_url: Url,
    main_hwnd: isize,
    host: Box<dyn LocalHost>,
    sink: OnceLock<EventSink>,
}

impl TauriExec {
    pub fn new(app: AppHandle, main: WebviewWindow, shell_url: Url, main_hwnd: isize, host: Box<dyn LocalHost>) -> Self {
        TauriExec { app, main, shell_url, main_hwnd, host, sink: OnceLock::new() }
    }

    /// Set once, after the `Shell` exists.
    pub fn set_sink(&self, sink: EventSink) {
        let _ = self.sink.set(sink);
    }

    fn context(&self) -> Option<HostContext> {
        let sink = self.sink.get()?.clone();
        Some(HostContext { app: self.app.clone(), sink, main_hwnd: self.main_hwnd })
    }
}

impl Exec for TauriExec {
    fn run_immediate(&self, effect: Effect, model: &Model) -> Vec<Event> {
        match effect {
            Effect::Navigate(url) => {
                let result = Url::parse(&url)
                    .map_err(|err| err.to_string())
                    .and_then(|parsed| self.main.navigate(parsed).map_err(|err| err.to_string()));
                if let Err(err) = result {
                    logger::error(format!("navigate to {} failed: {err}", logger::origin_of(&url)));
                    let target = model
                        .current
                        .clone()
                        .unwrap_or_else(|| Target::Remote(logger::origin_of(&url)));
                    return vec![Event::NavigateFailed(target)];
                }
            }
            Effect::ShowShellPage => {
                if let Err(err) = self.main.navigate(self.shell_url.clone()) {
                    logger::error(format!("could not show the shell page: {err}"));
                }
            }
            Effect::StartCheck(id, origin) => match self.sink.get().cloned() {
                Some(sink) => {
                    tauri::async_runtime::spawn(async move {
                        let event = if probe::check(&origin).await.is_reachable() {
                            Event::CheckOk(id)
                        } else {
                            Event::CheckFailed(id)
                        };
                        sink(event);
                    });
                }
                None => {
                    logger::error("StartCheck before the event sink was set");
                    return vec![Event::CheckFailed(id)];
                }
            },
            Effect::SpawnLocal => match self.context() {
                Some(ctx) => return self.host.spawn_local(&ctx),
                None => {
                    return vec![Event::LocalFailed("It stopped during startup.".to_string(), Vec::new())];
                }
            },
            // The history is updated by the dispatch loop.
            Effect::Record(_) | Effect::RemoveEntry(_) => {}
            Effect::FocusServersWindow => {
                if let Some(window) = self.app.get_webview_window("servers") {
                    let _ = window.set_focus();
                }
            }
            Effect::CloseServersWindow => {
                if let Some(window) = self.app.get_webview_window("servers") {
                    let _ = window.close();
                }
            }
            Effect::HideMain => {
                let _ = self.main.hide();
            }
            Effect::BeginShutdown(plan) => match self.context() {
                Some(ctx) => self.host.begin_shutdown(plan, &ctx),
                None => self.app.exit(0),
            },
            Effect::Exit => self.app.exit(0),
            Effect::OpenServersWindow | Effect::AskStopOnClose(_) => {
                logger::error("deferred effect reached run_immediate");
            }
        }
        Vec::new()
    }

    fn run_deferred(&self, effect: Effect) {
        let Some(ctx) = self.context() else {
            logger::error("deferred effect before the event sink was set");
            return;
        };
        match effect {
            Effect::OpenServersWindow => self.host.open_servers_window(&ctx),
            Effect::AskStopOnClose(kind) => self.host.ask_stop_on_close(kind, &ctx),
            other => logger::error(format!("immediate effect reached run_deferred: {other:?}")),
        }
    }
}
