//! The close prompt (design B2.14): a native Yes/No message box, No by default.

use crate::flow::AskKind;
use crate::logger;

pub const TITLE: &str = "Paperclip";

/// The exact prompt copy: heading, blank line, explanation.
pub fn text(kind: &AskKind) -> String {
    match kind {
        AskKind::FoundServer => {
            "Stop the local server too?\n\nIt was already running when Paperclip connected to it.".to_string()
        }
        AskKind::FoundDatabase { .. } => "Stop the local database too?\n\nIt was already running when Paperclip started its local server. Another Paperclip server may be using it."
            .to_string(),
    }
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Shows the prompt owned by `hwnd` (0 = no owner) and blocks until it is answered. True only
/// for Yes; No, closing the box and any failure (result 0) are false.
#[cfg(windows)]
pub fn ask(hwnd: isize, kind: &AskKind) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO,
    };

    let body = wide(&text(kind));
    let title = wide(TITLE);
    // SAFETY: both strings are NUL-terminated and outlive the call; `hwnd` is the owner window
    // captured at startup or null.
    let result = unsafe {
        MessageBoxW(
            hwnd as *mut core::ffi::c_void,
            body.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    if result == 0 {
        logger::error("the close prompt could not be shown; treating it as No");
    }
    result == IDYES
}

#[cfg(not(windows))]
pub fn ask(_hwnd: isize, _kind: &AskKind) -> bool {
    logger::error("the close prompt is only available on Windows; treating it as No");
    false
}
