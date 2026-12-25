#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    if let Err(error) = ui::run() {
        use windows::{
            Win32::UI::WindowsAndMessaging::*,
            core::{HSTRING, w},
        };
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(format!("{error:#}")),
                w!("WinOrdo"),
                MB_ICONERROR,
            );
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("WinOrdo requires Windows 10 or 11 (x64).");
}
