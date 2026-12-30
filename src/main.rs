//! lowbit: a miniature generative art engine that lives on the desktop.
#![windows_subsystem = "windows"]

mod config;
mod desktop;
mod gpu;
mod host;
mod scenes;
mod startup;
mod studio;
mod tools;

use windows::Win32::{
    Foundation::*,
    System::{Console::*, Threading::*},
    UI::WindowsAndMessaging::*,
};
use windows::core::*;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--settings") => studio::run(args.get(1).map(String::as_str)),
        Some("--quit") => {
            if let Some(host) = host::find() {
                unsafe { PostMessageW(Some(host), WM_CLOSE, WPARAM(0), LPARAM(0))? };
            }
            Ok(())
        }
        Some("--render") => tools::render(&args),
        Some("--bench") => {
            // A windowed program has no console of its own; borrow the caller's.
            unsafe { _ = AttachConsole(ATTACH_PARENT_PROCESS) };
            tools::bench(&args)
        }
        mode => {
            let awake = mode == Some("--awake");
            let quiet = awake || mode == Some("--quiet");
            unsafe {
                let _single = CreateMutexW(None, true, w!("Local\\lowbit"))?;
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    return if quiet { Ok(()) } else { studio::run(None) };
                }
                if !quiet {
                    host::open_studio();
                }
                host::run(awake)
            }
        }
    }
}
