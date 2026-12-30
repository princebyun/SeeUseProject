//! Native message boxes for problems that happen before any app window exists.
//!
//! Release builds have no console (`windows_subsystem = "windows"`), so a startup failure that is
//! only printed or panicked ends the app without the user seeing anything.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MESSAGEBOX_STYLE,
};

const TITLE: &str = "UsagePulse";

fn show(text: &str, icon: MESSAGEBOX_STYLE) {
    let text = HSTRING::from(text);
    let title = HSTRING::from(TITLE);
    // SAFETY: both strings are NUL-terminated and outlive this blocking call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_SETFOREGROUND | icon,
        );
    }
}

/// Shows an error and blocks until the user closes it.
pub fn show_error(text: &str) {
    show(text, MB_ICONERROR);
}

/// Shows a warning on its own thread so startup continues behind it.
pub fn show_warning_in_background(text: String) {
    std::thread::spawn(move || show(&text, MB_ICONWARNING));
}
