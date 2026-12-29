//! The shell: one `Mutex<Model>`, the dispatch loop, snapshots and the four IPC commands
//! (design B2.4). Rust never emits events; the shell page long-polls `watch_state`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::{State, WebviewWindow};
use tokio::sync::watch;

use crate::flow::{
    self, Effect, Event, FailureReason, FormError, Local, Model, Op, OpKind, Rejection, Tab, Target, View,
};
use crate::history::History;
use crate::settings::{Settings, SettingsFile, SettingsPatch};
use crate::{logger, server_url};

pub const INVALID_URL_MESSAGE: &str = "Enter an address like https://paperclip.example.com.";
pub const UNREACHABLE_MESSAGE: &str = "Can't reach that server.";
pub const WATCH_CAP: Duration = Duration::from_secs(20);

/// Runs effects for the dispatch loop.
pub trait Exec: Send + Sync + 'static {
    /// Runs an immediate effect while the model lock is held, so it must not block. `model` is
    /// the state after the reducer ran. Returns follow-up events, which the loop applies under
    /// the same guard (they are never re-dispatched).
    fn run_immediate(&self, effect: Effect, model: &Model) -> Vec<Event>;

    /// Runs a deferred effect on its own thread after the lock is released. Results come back
    /// through `Shell::dispatch`.
    fn run_deferred(&self, effect: Effect);
}

struct Inner {
    model: Model,
    history: History,
    settings_file: SettingsFile,
}

pub struct Shell {
    state: Mutex<Inner>,
    version_tx: watch::Sender<u64>,
    exec: Arc<dyn Exec>,
}

impl Shell {
    /// A shell whose settings are not persisted (defaults).
    pub fn new(history: History, exec: Arc<dyn Exec>) -> Self {
        Shell::with_settings(history, SettingsFile::in_memory(), exec)
    }

    /// A shell that loads its settings from `settings_file` and saves changes back to it.
    pub fn with_settings(history: History, settings_file: SettingsFile, exec: Arc<dyn Exec>) -> Self {
        let mut model = Model::new();
        model.servers = history.remotes();
        model.settings = settings_file.load();
        let (version_tx, _) = watch::channel(model.version);
        Shell { state: Mutex::new(Inner { model, history, settings_file }), version_tx, exec }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies `event` and everything its immediate effects produce under one lock, bumps
    /// `version` once, then runs deferred effects on their own threads after the lock drops.
    /// A rejected triggering event changes nothing and does not bump `version` (R3-7).
    pub fn dispatch(&self, event: Event) -> Result<(), Rejection> {
        let deferred = {
            let mut guard = self.lock();
            let Inner { model, history, settings_file } = &mut *guard;
            let mut queue = VecDeque::from([event]);
            let mut deferred = Vec::new();
            let mut triggering = true;
            while let Some(next) = queue.pop_front() {
                let effects = match flow::apply(model, next, history) {
                    Ok(effects) => effects,
                    Err(rejection) if triggering => return Err(rejection),
                    Err(rejection) => {
                        logger::warn(format!("follow-up event rejected: {rejection:?}"));
                        Vec::new()
                    }
                };
                triggering = false;
                for effect in effects {
                    match &effect {
                        Effect::Record(target) => {
                            history.record(target, logger::now_ms());
                            model.servers = history.remotes();
                        }
                        Effect::RemoveEntry(origin) => {
                            history.remove(origin);
                            model.servers = history.remotes();
                        }
                        Effect::SaveSettings(settings) => {
                            settings_file.save(settings);
                            logger::info(format!("settings changed: {}", settings.summary()));
                        }
                        _ => {}
                    }
                    if effect.is_deferred() {
                        deferred.push(effect);
                    } else {
                        queue.extend(self.exec.run_immediate(effect, model));
                    }
                }
            }
            model.version += 1;
            self.version_tx.send_replace(model.version);
            deferred
        };
        for effect in deferred {
            let exec = Arc::clone(&self.exec);
            std::thread::spawn(move || exec.run_deferred(effect));
        }
        Ok(())
    }

    /// A copy of the model, for tests and diagnostics.
    pub fn model(&self) -> Model {
        self.lock().model.clone()
    }

    pub fn version(&self) -> u64 {
        self.lock().model.version
    }

    pub fn close_requested(&self) -> bool {
        self.lock().model.close_requested()
    }

    /// Resolves when the version changes (a receiver for `watch_state`).
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.version_tx.subscribe()
    }

    /// The snapshot for the window with `label`, or `None` when `main` has left the shell page.
    pub fn snapshot(&self, label: &str) -> Option<Snapshot> {
        snapshot_for(label, &self.lock().model)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: u64,
    pub view: &'static str,
    pub tab: &'static str,
    pub target: Option<Target>,
    pub failure: Option<Failure>,
    pub current: Option<Target>,
    pub local: LocalSnapshot,
    pub servers: Vec<ServerRow>,
    pub op: Option<OpSnapshot>,
    pub form_error: Option<FormErrorSnapshot>,
    pub settings: Settings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Failure {
    pub reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocalSnapshot {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRow {
    pub url: String,
    pub host: String,
    pub current: bool,
    pub last_attempt_failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpSnapshot {
    pub kind: &'static str,
    pub target: Target,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormErrorSnapshot {
    pub kind: &'static str,
    pub message: &'static str,
}

/// The snapshot for the window labelled `label`. `None` for `main` when it shows a server
/// origin; `Some` for `servers` and for `main` on the shell page.
pub fn snapshot_for(label: &str, model: &Model) -> Option<Snapshot> {
    if label == "main" && !model.main_on_shell {
        return None;
    }
    let (view, target, failure) = match &model.view {
        View::Connecting(target) => ("connecting", Some(target.clone()), None),
        View::Starting => ("starting", None, None),
        View::Manager => ("manager", None, None),
        View::Connected => ("connected", None, None),
        View::Unreachable { target, reason } => {
            let failure = match reason {
                FailureReason::RemoteUnreachable => {
                    Failure { reason: "remote-unreachable", message: None, details: None }
                }
                FailureReason::LocalStopped => Failure { reason: "local-stopped", message: None, details: None },
                FailureReason::LocalFailed => {
                    let (message, details) = match &model.local {
                        Local::Failed { reason, details } => (Some(reason.clone()), Some(details.clone())),
                        _ => (None, None),
                    };
                    Failure { reason: "local-failed", message, details }
                }
            };
            ("unreachable", Some(target.clone()), Some(failure))
        }
    };
    let local = match &model.local {
        Local::Stopped => LocalSnapshot { status: "stopped", url: None, message: None, details: None },
        Local::Starting => LocalSnapshot { status: "starting", url: None, message: None, details: None },
        Local::Running { url, .. } => {
            LocalSnapshot { status: "running", url: Some(url.clone()), message: None, details: None }
        }
        Local::Failed { reason, details } => LocalSnapshot {
            status: "failed",
            url: None,
            message: Some(reason.clone()),
            details: Some(details.clone()),
        },
    };
    let servers = model
        .servers
        .iter()
        .map(|url| ServerRow {
            url: url.clone(),
            host: server_url::host_of(url),
            current: model.current.as_ref() == Some(&Target::Remote(url.clone())),
            last_attempt_failed: model.failed_attempts.contains(url),
        })
        .collect();
    let op = model.op.as_ref().map(|Op { kind, origin, .. }| OpSnapshot {
        kind: match kind {
            OpKind::Connect => "connect",
            OpKind::Add => "add",
        },
        target: Target::Remote(origin.clone()),
    });
    let form_error = model.form_error.map(|error| match error {
        FormError::InvalidUrl => FormErrorSnapshot { kind: "invalid-url", message: INVALID_URL_MESSAGE },
        FormError::Unreachable => FormErrorSnapshot { kind: "unreachable", message: UNREACHABLE_MESSAGE },
    });
    Some(Snapshot {
        version: model.version,
        view,
        tab: match model.tab {
            Tab::Servers => "servers",
            Tab::Settings => "settings",
        },
        target,
        failure,
        current: model.current.clone(),
        local,
        servers,
        op,
        form_error,
        settings: model.settings,
    })
}

/// Errors cross IPC as `{ kind, message }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandError {
    pub kind: String,
    pub message: String,
}

impl From<Rejection> for CommandError {
    fn from(rejection: Rejection) -> Self {
        match rejection {
            Rejection::Busy => CommandError { kind: "busy".into(), message: "Another connection is in progress.".into() },
            Rejection::Closing => CommandError { kind: "closing".into(), message: "Paperclip is closing.".into() },
        }
    }
}

/// Long-poll: waits until the version passes `since` (at most 20 s), then returns the caller's
/// snapshot. `None` once `main` has left the shell page.
#[tauri::command]
pub async fn watch_state(
    window: WebviewWindow,
    shell: State<'_, Arc<Shell>>,
    since: u64,
) -> Result<Option<Snapshot>, CommandError> {
    let mut receiver = shell.subscribe();
    let _ = tokio::time::timeout(WATCH_CAP, async {
        let _ = receiver.wait_for(|version| *version > since).await;
    })
    .await;
    Ok(shell.snapshot(window.label()))
}

#[tauri::command]
pub async fn connect(shell: State<'_, Arc<Shell>>, target: Target) -> Result<(), CommandError> {
    let event = match target {
        Target::Local => Event::ConnectLocal,
        Target::Remote(url) => match server_url::normalize(&url) {
            Ok(origin) => Event::ConnectRemote(origin),
            Err(_) => return Err(CommandError { kind: "invalid-url".into(), message: INVALID_URL_MESSAGE.into() }),
        },
    };
    shell.dispatch(event).map_err(CommandError::from)
}

#[tauri::command]
pub async fn add_server(shell: State<'_, Arc<Shell>>, input: String) -> Result<(), CommandError> {
    shell
        .dispatch(Event::AddServer(server_url::normalize(&input)))
        .map_err(CommandError::from)
}

/// Switches the manager tab ("servers" or "settings").
#[tauri::command]
pub async fn set_tab(shell: State<'_, Arc<Shell>>, tab: String) -> Result<(), CommandError> {
    let tab = match tab.as_str() {
        "servers" => Tab::Servers,
        "settings" => Tab::Settings,
        _ => return Ok(()),
    };
    shell.dispatch(Event::SetTab(tab)).map_err(CommandError::from)
}

/// Changes one or both settings; fields left out keep their value.
#[tauri::command]
pub async fn set_settings(shell: State<'_, Arc<Shell>>, patch: SettingsPatch) -> Result<(), CommandError> {
    shell.dispatch(Event::UpdateSettings(patch)).map_err(CommandError::from)
}

#[tauri::command]
pub async fn remove_server(shell: State<'_, Arc<Shell>>, url: String) -> Result<(), CommandError> {
    match server_url::normalize(&url) {
        Ok(origin) => shell.dispatch(Event::Remove(origin)).map_err(CommandError::from),
        Err(_) => Ok(()),
    }
}
