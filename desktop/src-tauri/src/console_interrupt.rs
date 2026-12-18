//! D4-A helper mode (design B2.14): `paperclip-desktop.exe --interrupt-console <pid>` sends Ctrl+C
//! to the console of the process `pid` and exits. It runs before Tauri starts, in a process
//! created with `DETACHED_PROCESS`, so it has no console of its own to lose.

/// The command-line flag that selects the helper mode.
pub const FLAG: &str = "--interrupt-console";

/// Exit code when the console could not be attached or the event could not be sent.
pub const EXIT_CANNOT_ATTACH: i32 = 2;

/// Runs the helper when `args` (including the program name) select it. Returns the exit code, or
/// `None` for a normal start.
pub fn maybe_run(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(FLAG) {
        return None;
    }
    match args.get(2).and_then(|pid| pid.parse::<u32>().ok()).filter(|pid| *pid > 0) {
        Some(pid) => Some(send_ctrl_c(pid)),
        None => Some(EXIT_CANNOT_ATTACH),
    }
}

/// `FreeConsole`, `AttachConsole(pid)`, ignore Ctrl+C in this process, `GenerateConsoleCtrlEvent`,
/// `FreeConsole`. Returns 0, or 2 when it cannot attach or send.
#[cfg(windows)]
pub fn send_ctrl_c(pid: u32) -> i32 {
    use windows_sys::Win32::System::Console::{
        AttachConsole, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler, CTRL_C_EVENT,
    };

    // SAFETY: plain console calls with no pointers other than the null handler (which means
    // "ignore Ctrl+C in this process").
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return EXIT_CANNOT_ATTACH;
        }
        SetConsoleCtrlHandler(None, 1);
        let sent = GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0;
        FreeConsole();
        if sent {
            0
        } else {
            EXIT_CANNOT_ATTACH
        }
    }
}

#[cfg(not(windows))]
pub fn send_ctrl_c(_pid: u32) -> i32 {
    EXIT_CANNOT_ATTACH
}
