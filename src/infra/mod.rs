pub mod power;
pub mod probes;
pub mod stores;
pub mod temp_cleanup;
pub mod tweaks;

pub use power::PowerCfgClient;
pub use probes::{
    BackgroundAppProbe, GameModeProbe, GamingReadinessProbe, HardwareProbe, InstalledAppProbe,
    NetworkProbe, SettingsLinks, StartupProbe,
};
pub use stores::{gametune_data_dir, gametune_data_dir_checked, ActionLogStore, UserSettingsStore};
pub use temp_cleanup::{RecycleBinPolicy, TempCleanupIo};
pub use tweaks::{AdvancedTweaksClient, DebloatClient, RamOptimizer, WindowsTweaksClient};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_current_process_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

pub fn relaunch_self_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Could not resolve current executable path: {e}"))?;
    let exe_str = exe.to_string_lossy().into_owned();
    let op = to_wide("runas");
    let file = to_wide(&exe_str);
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        let err = std::io::Error::last_os_error();
        return Err(format!(
            "Failed to elevate GameTune (ShellExecuteW code {}): {err}",
            res as isize
        ));
    }
    Ok(())
}
