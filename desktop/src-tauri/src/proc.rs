//! The only place that builds `std::process::Command` for child processes (design B2.3, R3-6).
//!
//! Every process the shell spawns gets `CREATE_NO_WINDOW`, so no console window appears.

use std::ffi::OsStr;
use std::process::Command;

/// Windows `CREATE_NO_WINDOW`: a console process gets a console without a window.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A command whose process gets no visible console window.
pub fn hidden_command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program.as_ref());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// `%SystemRoot%\System32\taskkill.exe /F /T /PID <pid>`, hidden.
pub fn taskkill_command(pid: u32) -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let program = std::path::Path::new(&root).join("System32").join("taskkill.exe");
    let mut command = hidden_command(program);
    command.args(["/F", "/T", "/PID"]).arg(pid.to_string());
    command
}
