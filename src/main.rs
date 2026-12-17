#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub use gametune_core::{domain, infra, services};
mod soft_renderer;
mod ui;

fn main() {
    if let Some(code) = ui::handle_advanced_cli_if_present() {
        std::process::exit(code);
    }
    if !infra::is_current_process_elevated() {
        match infra::relaunch_self_as_admin() {
            Ok(()) => return,
            Err(err) => {
                let title = infra::to_wide("GameTune — Administrator Permissions Required");
                let text = infra::to_wide(&format!(
                    "GameTune requires Administrator permissions on startup to read and apply Windows optimizations safely.\n\nDetails: {err}"
                ));
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                        std::ptr::null_mut(),
                        text.as_ptr(),
                        title.as_ptr(),
                        windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                            | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                    );
                }
                std::process::exit(1);
            }
        }
    }
    ui::run_gui();
}
