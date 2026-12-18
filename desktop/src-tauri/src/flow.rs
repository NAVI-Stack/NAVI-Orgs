//! The pure reducer (design B2.4): `apply(&mut Model, Event, &History) -> Result<Vec<Effect>, Rejection>`.
//!
//! No IO and no Tauri types. `shell.rs` runs the returned effects. A rejected event leaves the
//! model unchanged (R3-7). `Model.version` is bumped by the dispatcher, never here.

use std::collections::BTreeSet;

pub use crate::history::Target;
use crate::history::History;
use crate::server_url::InvalidUrl;

/// Why an event was refused. Only the event that triggered a dispatch can be rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// A reachability check is already in flight.
    Busy,
    /// The app is closing.
    Closing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    RemoteUnreachable,
    LocalStopped,
    LocalFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Connecting(Target),
    Starting,
    Unreachable { target: Target, reason: FailureReason },
    Manager,
    Connected,
}

/// Ownership of the database behind the app's own local server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Db {
    /// The app's server started it (it is in the app's job).
    App,
    /// It was already running when the app's server started.
    Found { pid: u32, data_dir: String },
    /// External, or ownership could not be determined. Never prompts.
    NotTracked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    App { db: Db },
    Found { pid: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Local {
    Stopped,
    Starting,
    Running { url: String, owner: Owner },
    Failed { reason: String, details: Vec<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Connect,
    Add,
}

/// The one reachability check in flight. `Model.op.is_some()` means busy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Op {
    pub id: u64,
    pub kind: OpKind,
    pub origin: String,
    /// The entry was removed while the check ran; a later `CheckOk` must not re-record it (I6).
    pub removed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormError {
    InvalidUrl,
    Unreachable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServersWindow {
    Closed,
    Opening { close_on_open: bool },
    Open,
}

/// What the close prompt asks about. `FoundDatabase` carries the database so the answer does
/// not depend on the app's server still running (R3-4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskKind {
    FoundServer,
    FoundDatabase { pid: u32, data_dir: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Close {
    NotRequested,
    Asking(AskKind),
    ShuttingDown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundDb {
    pub pid: u32,
    pub data_dir: String,
}

/// What the shutdown thread must stop.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShutdownPlan {
    pub own_server: bool,
    pub found_db: Option<FoundDb>,
    pub found_server: Option<u32>,
}

impl ShutdownPlan {
    pub fn is_empty(&self) -> bool {
        !self.own_server && self.found_db.is_none() && self.found_server.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// +1 per accepted dispatch (set by the dispatcher).
    pub version: u64,
    /// `main` shows the bundled shell page (true) or a server origin (false).
    pub main_on_shell: bool,
    pub view: View,
    /// What `main` was last navigated to; `None` after local-stopped.
    pub current: Option<Target>,
    pub local: Local,
    /// Navigate `main` to the local server when it becomes ready.
    pub pending_local_connect: bool,
    pub op: Option<Op>,
    /// Origins whose last connect attempt failed (manager "Can't reach" marks).
    pub failed_attempts: BTreeSet<String>,
    pub form_error: Option<FormError>,
    pub servers_window: ServersWindow,
    pub close: Close,
    /// Saved remote origins, newest first. Kept in sync with the history by the dispatcher.
    pub servers: Vec<String>,
    /// Source of `Op.id`.
    pub op_seq: u64,
}

impl Model {
    pub fn new() -> Self {
        Model {
            version: 0,
            main_on_shell: true,
            view: View::Manager,
            current: None,
            local: Local::Stopped,
            pending_local_connect: false,
            op: None,
            failed_attempts: BTreeSet::new(),
            form_error: None,
            servers_window: ServersWindow::Closed,
            close: Close::NotRequested,
            servers: Vec::new(),
            op_seq: 0,
        }
    }

    pub fn busy(&self) -> bool {
        self.op.is_some()
    }

    /// `close != NotRequested`.
    pub fn close_requested(&self) -> bool {
        self.close != Close::NotRequested
    }
}

impl Default for Model {
    fn default() -> Self {
        Model::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// App start, with the last connected target from the history.
    Launch(Option<Target>),
    ConnectRemote(String),
    /// `Ok` carries the normalized origin.
    AddServer(Result<String, InvalidUrl>),
    CheckOk(u64),
    CheckFailed(u64),
    ConnectLocal,
    LocalReady { url: String, db: Db },
    LocalFound { url: String, pid: u32 },
    LocalFailed(String, Vec<String>),
    LocalExited(Option<i32>),
    NavigateFailed(Target),
    Remove(String),
    ShowServers,
    ServersWindowOpened,
    ServersWindowClosed,
    CloseRequested,
    CloseAnswer(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    // Immediate: run under the model lock; non-blocking only.
    Navigate(String),
    ShowShellPage,
    StartCheck(u64, String),
    SpawnLocal,
    Record(Target),
    RemoveEntry(String),
    FocusServersWindow,
    CloseServersWindow,
    HideMain,
    BeginShutdown(ShutdownPlan),
    Exit,
    // Deferred: run on their own thread after the lock is released.
    OpenServersWindow,
    AskStopOnClose(AskKind),
}

impl Effect {
    pub fn is_deferred(&self) -> bool {
        matches!(self, Effect::OpenServersWindow | Effect::AskStopOnClose(_))
    }
}

/// Applies one event. On `Err` the model is unchanged.
pub fn apply(model: &mut Model, event: Event, _history: &History) -> Result<Vec<Effect>, Rejection> {
    let mut fx = Vec::new();
    match event {
        Event::Launch(last) => match last {
            None => set_view(model, View::Manager),
            Some(Target::Local) => connect_local(model, &mut fx)?,
            Some(Target::Remote(origin)) => connect_remote(model, origin, &mut fx)?,
        },
        Event::ConnectRemote(origin) => connect_remote(model, origin, &mut fx)?,
        Event::AddServer(Ok(origin)) => {
            guard(model)?;
            model.form_error = None;
            let id = next_op_id(model);
            model.op = Some(Op { id, kind: OpKind::Add, origin: origin.clone(), removed: false });
            model.pending_local_connect = false;
            fx.push(Effect::StartCheck(id, origin));
        }
        Event::AddServer(Err(InvalidUrl)) => {
            model.form_error = Some(FormError::InvalidUrl);
        }
        Event::CheckOk(id) => {
            if model.close_requested() || !op_matches(model, id) {
                return Ok(fx);
            }
            if let Some(op) = model.op.take() {
                let record = !op.removed;
                go_connected(model, Target::Remote(op.origin.clone()), op.origin, record, &mut fx);
            }
        }
        Event::CheckFailed(id) => {
            if model.close_requested() || !op_matches(model, id) {
                return Ok(fx);
            }
            if let Some(op) = model.op.take() {
                match op.kind {
                    OpKind::Connect => {
                        model.failed_attempts.insert(op.origin.clone());
                        if model.main_on_shell {
                            set_view(
                                model,
                                View::Unreachable {
                                    target: Target::Remote(op.origin),
                                    reason: FailureReason::RemoteUnreachable,
                                },
                            );
                        }
                    }
                    OpKind::Add => model.form_error = Some(FormError::Unreachable),
                }
            }
        }
        Event::ConnectLocal => connect_local(model, &mut fx)?,
        Event::LocalReady { url, db } => {
            model.local = Local::Running { url: url.clone(), owner: Owner::App { db } };
            local_became_ready(model, url, &mut fx);
        }
        Event::LocalFound { url, pid } => {
            model.local = Local::Running { url: url.clone(), owner: Owner::Found { pid } };
            local_became_ready(model, url, &mut fx);
        }
        Event::LocalFailed(reason, details) => {
            model.local = Local::Failed { reason, details };
            if model.pending_local_connect {
                model.pending_local_connect = false;
                if model.main_on_shell && !model.close_requested() {
                    set_view(
                        model,
                        View::Unreachable { target: Target::Local, reason: FailureReason::LocalFailed },
                    );
                }
            }
        }
        Event::LocalExited(_code) => {
            if matches!(model.local, Local::Running { .. }) {
                model.local = Local::Stopped;
                if model.current == Some(Target::Local) && !model.main_on_shell && !model.close_requested() {
                    fx.push(Effect::ShowShellPage);
                    model.main_on_shell = true;
                    model.current = None;
                    set_view(
                        model,
                        View::Unreachable { target: Target::Local, reason: FailureReason::LocalStopped },
                    );
                }
            }
        }
        Event::NavigateFailed(target) => {
            let reason = match target {
                Target::Local => FailureReason::LocalStopped,
                Target::Remote(_) => FailureReason::RemoteUnreachable,
            };
            model.main_on_shell = true;
            model.current = None;
            set_view(model, View::Unreachable { target, reason });
        }
        Event::Remove(origin) => {
            if model.close_requested() {
                return Ok(fx);
            }
            model.failed_attempts.remove(&origin);
            if let Some(op) = model.op.as_mut() {
                if op.origin == origin {
                    op.removed = true;
                }
            }
            fx.push(Effect::RemoveEntry(origin));
        }
        Event::ShowServers => {
            if model.close_requested() {
                return Ok(fx);
            }
            model.form_error = None;
            if model.main_on_shell {
                set_view(model, View::Manager);
            } else {
                match model.servers_window {
                    ServersWindow::Closed => {
                        model.servers_window = ServersWindow::Opening { close_on_open: false };
                        fx.push(Effect::OpenServersWindow);
                    }
                    ServersWindow::Opening { .. } | ServersWindow::Open => {
                        fx.push(Effect::FocusServersWindow);
                    }
                }
            }
        }
        Event::ServersWindowOpened => {
            let close_on_open =
                matches!(model.servers_window, ServersWindow::Opening { close_on_open: true });
            model.servers_window = ServersWindow::Open;
            if close_on_open || model.close_requested() {
                fx.push(Effect::CloseServersWindow);
            }
        }
        Event::ServersWindowClosed => {
            model.servers_window = ServersWindow::Closed;
        }
        Event::CloseRequested => {
            if model.close_requested() {
                return Ok(fx);
            }
            close_servers_window(model, &mut fx);
            let ask = match &model.local {
                Local::Running { owner: Owner::Found { .. }, .. } => Some(AskKind::FoundServer),
                Local::Running { owner: Owner::App { db: Db::Found { pid, data_dir } }, .. } => {
                    Some(AskKind::FoundDatabase { pid: *pid, data_dir: data_dir.clone() })
                }
                _ => None,
            };
            match ask {
                Some(kind) => {
                    model.close = Close::Asking(kind.clone());
                    fx.push(Effect::AskStopOnClose(kind));
                }
                None => {
                    model.close = Close::ShuttingDown;
                    fx.push(Effect::HideMain);
                    let plan = ShutdownPlan { own_server: own_server(model), ..ShutdownPlan::default() };
                    fx.push(shutdown_effect(plan));
                }
            }
        }
        Event::CloseAnswer(stop) => {
            let Close::Asking(kind) = model.close.clone() else {
                return Ok(fx);
            };
            model.close = Close::ShuttingDown;
            fx.push(Effect::HideMain);
            let mut plan = ShutdownPlan { own_server: own_server(model), ..ShutdownPlan::default() };
            if stop {
                match kind {
                    // R3-4: built from the prompt payload, whatever `local` is now.
                    AskKind::FoundDatabase { pid, data_dir } => {
                        plan.found_db = Some(FoundDb { pid, data_dir });
                    }
                    AskKind::FoundServer => {
                        if let Local::Running { owner: Owner::Found { pid }, .. } = &model.local {
                            plan.found_server = Some(*pid);
                        }
                    }
                }
            }
            fx.push(shutdown_effect(plan));
        }
    }
    Ok(fx)
}

/// Close first, then busy. Pure: changes nothing.
fn guard(model: &Model) -> Result<(), Rejection> {
    if model.close_requested() {
        Err(Rejection::Closing)
    } else if model.busy() {
        Err(Rejection::Busy)
    } else {
        Ok(())
    }
}

fn set_view(model: &mut Model, view: View) {
    model.view = view;
    model.form_error = None;
}

fn next_op_id(model: &mut Model) -> u64 {
    model.op_seq += 1;
    model.op_seq
}

fn op_matches(model: &Model, id: u64) -> bool {
    model.op.as_ref().is_some_and(|op| op.id == id)
}

/// The app's own server is (or will be) running, so shutdown must stop it.
fn own_server(model: &Model) -> bool {
    matches!(
        model.local,
        Local::Starting | Local::Running { owner: Owner::App { .. }, .. }
    )
}

fn shutdown_effect(plan: ShutdownPlan) -> Effect {
    if plan.is_empty() {
        Effect::Exit
    } else {
        Effect::BeginShutdown(plan)
    }
}

fn close_servers_window(model: &mut Model, fx: &mut Vec<Effect>) {
    match model.servers_window {
        ServersWindow::Open => fx.push(Effect::CloseServersWindow),
        ServersWindow::Opening { .. } => {
            model.servers_window = ServersWindow::Opening { close_on_open: true };
        }
        ServersWindow::Closed => {}
    }
}

fn connect_remote(model: &mut Model, origin: String, fx: &mut Vec<Effect>) -> Result<(), Rejection> {
    guard(model)?;
    model.form_error = None;
    let id = next_op_id(model);
    model.op = Some(Op { id, kind: OpKind::Connect, origin: origin.clone(), removed: false });
    model.pending_local_connect = false;
    fx.push(Effect::StartCheck(id, origin.clone()));
    if model.main_on_shell {
        set_view(model, View::Connecting(Target::Remote(origin)));
    }
    Ok(())
}

fn connect_local(model: &mut Model, fx: &mut Vec<Effect>) -> Result<(), Rejection> {
    guard(model)?;
    model.form_error = None;
    match &model.local {
        Local::Running { url, .. } => {
            let url = url.clone();
            go_connected(model, Target::Local, url, true, fx);
        }
        // R3-2: `Starting` also covers the window after a failed health check until the app's
        // node has exited and the job drained (`LocalFailed` is only dispatched after that), so
        // a second start is never spawned on top of it.
        Local::Starting => {
            model.pending_local_connect = true;
            if model.main_on_shell {
                set_view(model, View::Starting);
            }
        }
        Local::Stopped | Local::Failed { .. } => {
            model.local = Local::Starting;
            model.pending_local_connect = true;
            if model.main_on_shell {
                set_view(model, View::Starting);
            }
            fx.push(Effect::SpawnLocal);
        }
    }
    Ok(())
}

fn local_became_ready(model: &mut Model, url: String, fx: &mut Vec<Effect>) {
    if model.pending_local_connect && !model.close_requested() {
        model.pending_local_connect = false;
        go_connected(model, Target::Local, url, true, fx);
    }
}

/// Navigates `main` to `url` as the connected server `target` (the `CheckOk` rule).
fn go_connected(model: &mut Model, target: Target, url: String, record: bool, fx: &mut Vec<Effect>) {
    fx.push(Effect::Navigate(url));
    model.main_on_shell = false;
    model.current = Some(target.clone());
    set_view(model, View::Connected);
    if let Target::Remote(origin) = &target {
        model.failed_attempts.remove(origin);
    }
    if record {
        fx.push(Effect::Record(target));
    }
    model.form_error = None;
    close_servers_window(model, fx);
}
