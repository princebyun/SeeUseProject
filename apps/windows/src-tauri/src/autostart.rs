//! Optional start with Windows: one value under the user's `Run` key.
//!
//! The registry is the only place that stores this choice, so the switch in the app always shows
//! what Windows will do. The uninstaller removes a value named like the product.

use std::path::Path;
use windows::core::{Error, HSTRING};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

/// Argument of a start with Windows: only the tray icon and the widget appear.
pub const TRAY_ONLY_ARG: &str = "--tray";

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "UsagePulse";

pub struct Autostart {
    key: HSTRING,
    command: String,
}

impl Autostart {
    pub fn for_current_exe() -> std::io::Result<Self> {
        Ok(Self::new(RUN_KEY, &std::env::current_exe()?))
    }

    fn new(key: &str, exe: &Path) -> Self {
        Self {
            key: HSTRING::from(key),
            command: format!("\"{}\" {TRAY_ONLY_ARG}", exe.display()),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.saved_command().is_some()
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), Error> {
        let name = HSTRING::from(VALUE_NAME);
        if enabled {
            let data: Vec<u16> = self.command.encode_utf16().chain([0]).collect();
            let bytes = u32::try_from(data.len() * 2).expect("command line fits into the registry");
            // SAFETY: `data` is a NUL-terminated string of `bytes` bytes that outlives the call.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &self.key,
                    &name,
                    REG_SZ.0,
                    Some(data.as_ptr().cast()),
                    bytes,
                )
            }
            .ok()
        } else {
            // SAFETY: both strings outlive the call.
            let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &self.key, &name) };
            if result == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            result.ok()
        }
    }

    /// Follows a program file that was moved (portable version) since the option was turned on.
    pub fn repair(&self) -> Result<(), Error> {
        match self.saved_command() {
            Some(saved) if saved != self.command => self.set_enabled(true),
            _ => Ok(()),
        }
    }

    fn saved_command(&self) -> Option<String> {
        let name = HSTRING::from(VALUE_NAME);
        let mut data = [0u16; 1024];
        let mut bytes = u32::try_from(std::mem::size_of_val(&data)).ok()?;
        // SAFETY: `bytes` is the size of the buffer; the call always terminates the string.
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &self.key,
                &name,
                RRF_RT_REG_SZ,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if result.is_err() {
            return None;
        }
        let length = data.iter().position(|unit| *unit == 0)?;
        Some(String::from_utf16_lossy(&data[..length]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteKeyW;

    /// Key of this test run only; removed at the end even when an assertion fails.
    struct TestKey(String);

    impl Drop for TestKey {
        fn drop(&mut self) {
            // SAFETY: the string outlives the call.
            let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(self.0.as_str())) };
        }
    }

    #[test]
    fn switch_writes_removes_and_repairs_the_start_command() {
        let key = TestKey(format!("Software\\UsagePulseTest-{}", std::process::id()));
        let autostart = Autostart::new(&key.0, Path::new("C:\\Program Files\\UsagePulse\\한글.exe"));
        assert!(!autostart.is_enabled());
        autostart.repair().unwrap();
        autostart.set_enabled(false).unwrap();
        assert!(!autostart.is_enabled(), "repair must not turn the option on");

        autostart.set_enabled(true).unwrap();
        assert_eq!(
            autostart.saved_command().as_deref(),
            Some("\"C:\\Program Files\\UsagePulse\\한글.exe\" --tray")
        );

        let moved = Autostart::new(&key.0, Path::new("D:\\Tools\\UsagePulse.exe"));
        moved.repair().unwrap();
        assert_eq!(
            autostart.saved_command().as_deref(),
            Some("\"D:\\Tools\\UsagePulse.exe\" --tray")
        );

        moved.set_enabled(false).unwrap();
        assert!(!autostart.is_enabled());
    }
}
