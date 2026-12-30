//! The "start with Windows" entry, under the current user's Run key.
use windows::{
    Win32::{Foundation::ERROR_SUCCESS, System::Registry::*},
    core::*,
};

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("lowbit");

pub fn enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

pub fn set(on: bool) {
    unsafe {
        if !on {
            _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME);
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let command = HSTRING::from(format!("\"{}\" --quiet", exe.display()));
        let bytes = (command.len() as u32 + 1) * 2;
        _ = RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(command.as_ptr() as _), bytes);
    }
}
