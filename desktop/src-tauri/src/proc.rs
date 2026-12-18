//! The only place that builds `std::process::Command` for child processes (design B2.3, R3-6).
//!
//! Every helper process the shell starts gets `CREATE_NO_WINDOW`. The one exception is the
//! Ctrl+C helper of the found-server stop, which must have no console at all
//! (`DETACHED_PROCESS`), so it can attach to the target's console.

use std::ffi::OsStr;
use std::process::Command;

/// Windows `CREATE_NO_WINDOW`: a console process gets a console without a window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Windows `DETACHED_PROCESS`: the process has no console.
pub const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Which creation flags a child gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Everything except the Ctrl+C helper.
    Hidden,
    /// The Ctrl+C helper only.
    Detached,
}

/// The Windows creation flags for `kind`.
pub fn flags_for(kind: Kind) -> u32 {
    match kind {
        Kind::Hidden => CREATE_NO_WINDOW,
        Kind::Detached => DETACHED_PROCESS,
    }
}

fn command(program: &OsStr, kind: Kind) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(flags_for(kind));
    }
    #[cfg(not(windows))]
    let _ = kind;
    command
}

/// A command whose process gets no visible console window.
pub fn hidden_command(program: impl AsRef<OsStr>) -> Command {
    command(program.as_ref(), Kind::Hidden)
}

/// A command whose process has no console. Used only for the D4-A Ctrl+C helper.
pub fn detached_command(program: impl AsRef<OsStr>) -> Command {
    command(program.as_ref(), Kind::Detached)
}

/// `%SystemRoot%\System32\taskkill.exe /F /T /PID <pid>`, hidden.
pub fn taskkill_command(pid: u32) -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let program = std::path::Path::new(&root).join("System32").join("taskkill.exe");
    let mut command = hidden_command(program);
    command.args(["/F", "/T", "/PID"]).arg(pid.to_string());
    command
}
