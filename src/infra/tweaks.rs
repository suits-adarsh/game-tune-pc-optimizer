use crate::domain::{
    format_bytes, verify_advanced_state_matches, AdvancedTweakCatalog, AdvancedTweakKind,
    BloatAppCandidate, BloatwareCatalog, GamingConfigParser, MemoryStatusSnapshot, RamTrimResult,
    TweakState, ABSENT_SENTINEL,
};
use crate::infra::{gametune_data_dir, is_current_process_elevated, CREATE_NO_WINDOW};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA,
};

#[link(name = "kernel32")]
extern "system" {
    fn ProcessIdToSessionId(dwProcessId: u32, pSessionId: *mut u32) -> i32;
}
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, ANIMATIONINFO, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETMOUSE,
    SPI_SETANIMATION, SPI_SETMOUSE,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE};
use winreg::RegKey;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryBackupValue {
    #[serde(alias = "SubKey")]
    pub sub_key: String,
    #[serde(alias = "ValueName")]
    pub value_name: String,
    #[serde(alias = "Existed")]
    pub existed: bool,
    #[serde(default, alias = "DwordValue", deserialize_with = "deserialize_opt_u32_lossless")]
    pub dword_value: Option<u32>,
    #[serde(default, alias = "StringValue")]
    pub string_value: Option<String>,
}

fn deserialize_opt_u32_lossless<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<i64>::deserialize(deserializer)?;
    Ok(opt.map(|v| v as u32))
}

pub struct WindowsTweaksClient {
    backup_path: PathBuf,
}

impl WindowsTweaksClient {
    pub fn new() -> Self {
        Self {
            backup_path: gametune_data_dir().join("tweak-backups.json"),
        }
    }

    pub fn saved_backup_count(&self) -> usize {
        self.load_backups_checked().map(|m| m.len()).unwrap_or(0)
    }

    pub fn read_all(&self) -> Vec<TweakState> {
        let (b, backup_err) = match self.load_backups_checked() {
            Ok(m) => (m, None),
            Err(e) => (HashMap::new(), Some(format!("Backup file error: {e}"))),
        };
        let mut items = vec![
            Self::read_game_mode(&b),
            Self::read_game_dvr(&b),
            Self::read_windowed_opt(&b),
            Self::read_mouse_accel(&b),
            Self::read_sticky_keys(&b),
            Self::read_gamebar_tips(&b),
            Self::read_animations(&b),
            Self::read_transparency(&b),
            Self::read_bg_apps(&b),
            Self::read_local_search(&b),
            Self::read_widgets(&b),
            Self::read_ad_privacy(&b),
            Self::read_spotlight(&b),
            Self::read_autoplay(&b),
        ];
        if let Some(err) = backup_err {
            for item in &mut items {
                if item.error_note.is_none() {
                    item.error_note = Some(err.clone());
                }
            }
        }
        items
    }

    pub fn target_path_for(tweak_id: &str) -> &'static str {
        match tweak_id {
            "game_mode" => r"HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled",
            "disable_game_dvr" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR + HKCU\System\GameConfigStore",
            "windowed_opt" => r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences\DirectXUserGlobalSettings",
            "disable_mouse_accel" => r"HKCU\Control Panel\Mouse + SystemParametersInfoW(SPI_SETMOUSE)",
            "disable_sticky_keys" => r"HKCU\Control Panel\Accessibility\{StickyKeys,ToggleKeys,Keyboard Response}",
            "hide_gamebar_tips" => r"HKCU\Software\Microsoft\GameBar\{ShowStartupPanel,UseNexusForGameBarEnabled}",
            "disable_animations" => r"HKCU\Control Panel\Desktop\WindowMetrics\MinAnimate + TaskbarAnimations",
            "disable_transparency" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\EnableTransparency",
            "reduce_bg_apps" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
            "local_search_only" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\Search\BingSearchEnabled",
            "disable_widgets" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDa",
            "disable_ad_privacy" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo + Privacy",
            "disable_spotlight" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "disable_autoplay" => r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers\DisableAutoplay",
            _ => "",
        }
    }

    pub fn apply(&self, tweak_id: &str) -> Result<String, String> {
        let mut backups = self.load_backups_checked()?;
        let msg = match tweak_id {
            "game_mode" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([(
                        "game_mode".into(),
                        Self::read_backup(r"Software\Microsoft\GameBar", "AutoGameModeEnabled")?,
                    )]),
                );
                Self::set_dword(r"Software\Microsoft\GameBar", "AutoGameModeEnabled", 1)?;
                "Enabled Windows Game Mode (verified AutoGameModeEnabled=1)."
            }
            "disable_game_dvr" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "app_capture".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
                                "AppCaptureEnabled",
                            )?,
                        ),
                        (
                            "dvr_enabled".into(),
                            Self::read_backup(r"System\GameConfigStore", "GameDVR_Enabled")?,
                        ),
                    ]),
                );
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
                    "AppCaptureEnabled",
                    0,
                )?;
                Self::set_dword(r"System\GameConfigStore", "GameDVR_Enabled", 0)?;
                "Turned off background Game DVR clip recording (verified=0)."
            }
            "windowed_opt" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([(
                        "dx_global".into(),
                        Self::read_backup(
                            r"Software\Microsoft\DirectX\UserGpuPreferences",
                            "DirectXUserGlobalSettings",
                        )?,
                    )]),
                );
                let cur = Self::read_string(
                    r"Software\Microsoft\DirectX\UserGpuPreferences",
                    "DirectXUserGlobalSettings",
                );
                let updated =
                    GamingConfigParser::set_windowed_optimization_flag(cur.as_deref(), true);
                Self::set_string(
                    r"Software\Microsoft\DirectX\UserGpuPreferences",
                    "DirectXUserGlobalSettings",
                    &updated,
                )?;
                "Enabled Low-Latency Windowed Game optimizations (verified SwapEffectUpgradeEnable=1)."
            }
            "disable_mouse_accel" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "speed".into(),
                            Self::read_backup(r"Control Panel\Mouse", "MouseSpeed")?,
                        ),
                        (
                            "t1".into(),
                            Self::read_backup(r"Control Panel\Mouse", "MouseThreshold1")?,
                        ),
                        (
                            "t2".into(),
                            Self::read_backup(r"Control Panel\Mouse", "MouseThreshold2")?,
                        ),
                    ]),
                );
                Self::set_string(r"Control Panel\Mouse", "MouseSpeed", "0")?;
                Self::set_string(r"Control Panel\Mouse", "MouseThreshold1", "0")?;
                Self::set_string(r"Control Panel\Mouse", "MouseThreshold2", "0")?;
                Self::apply_mouse_params(0, 0, 0)?;
                "Switched mouse input to 1:1 raw precision (registry & SPI verified)."
            }
            "disable_sticky_keys" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "sticky".into(),
                            Self::read_backup(r"Control Panel\Accessibility\StickyKeys", "Flags")?,
                        ),
                        (
                            "toggle".into(),
                            Self::read_backup(r"Control Panel\Accessibility\ToggleKeys", "Flags")?,
                        ),
                        (
                            "filter".into(),
                            Self::read_backup(
                                r"Control Panel\Accessibility\Keyboard Response",
                                "Flags",
                            )?,
                        ),
                    ]),
                );
                Self::set_string(r"Control Panel\Accessibility\StickyKeys", "Flags", "506")?;
                Self::set_string(r"Control Panel\Accessibility\ToggleKeys", "Flags", "58")?;
                Self::set_string(
                    r"Control Panel\Accessibility\Keyboard Response",
                    "Flags",
                    "122",
                )?;
                "Turned off Sticky, Toggle, and Filter Keys shortcut popups (verified)."
            }
            "hide_gamebar_tips" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "startup".into(),
                            Self::read_backup(r"Software\Microsoft\GameBar", "ShowStartupPanel")?,
                        ),
                        (
                            "nexus".into(),
                            Self::read_backup(
                                r"Software\Microsoft\GameBar",
                                "UseNexusForGameBarEnabled",
                            )?,
                        ),
                    ]),
                );
                Self::set_dword(r"Software\Microsoft\GameBar", "ShowStartupPanel", 0)?;
                Self::set_dword(r"Software\Microsoft\GameBar", "UseNexusForGameBarEnabled", 0)?;
                "Hid Game Bar startup popups and controller overlay triggers (verified)."
            }
            "disable_animations" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "min_anim".into(),
                            Self::read_backup(r"Control Panel\Desktop\WindowMetrics", "MinAnimate")?,
                        ),
                        (
                            "taskbar_anim".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                                "TaskbarAnimations",
                            )?,
                        ),
                    ]),
                );
                Self::set_string(r"Control Panel\Desktop\WindowMetrics", "MinAnimate", "0")?;
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                    "TaskbarAnimations",
                    0,
                )?;
                Self::apply_min_animation(false)?;
                "Disabled window minimize/maximize animations (registry & SPI verified)."
            }
            "disable_transparency" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([(
                        "transparency".into(),
                        Self::read_backup(
                            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                            "EnableTransparency",
                        )?,
                    )]),
                );
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                    "EnableTransparency",
                    0,
                )?;
                "Turned off translucent UI blur (verified EnableTransparency=0)."
            }
            "reduce_bg_apps" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "bg_global".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
                                "GlobalUserDisabled",
                            )?,
                        ),
                        (
                            "tips".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                                "SubscribedContent-338389Enabled",
                            )?,
                        ),
                        (
                            "suggestions".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                                "SystemPaneSuggestionsEnabled",
                            )?,
                        ),
                    ]),
                );
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
                    "GlobalUserDisabled",
                    1,
                )?;
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                    "SubscribedContent-338389Enabled",
                    0,
                )?;
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                    "SystemPaneSuggestionsEnabled",
                    0,
                )?;
                "Paused background Store app wakeups and Start suggestions (verified)."
            }
            "local_search_only" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "bing".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\Search",
                                "BingSearchEnabled",
                            )?,
                        ),
                        (
                            "dynamic".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\SearchSettings",
                                "IsDynamicSearchBoxEnabled",
                            )?,
                        ),
                    ]),
                );
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\Search",
                    "BingSearchEnabled",
                    0,
                )?;
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\SearchSettings",
                    "IsDynamicSearchBoxEnabled",
                    0,
                )?;
                "Switched Start Search to local results only (verified)."
            }
            "disable_widgets" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([(
                        "widgets".into(),
                        Self::read_backup(
                            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                            "TaskbarDa",
                        )?,
                    )]),
                );
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                    "TaskbarDa",
                    0,
                )?;
                "Turned off Taskbar Widgets & News feed (verified TaskbarDa=0)."
            }
            "disable_ad_privacy" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "ad_id".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
                                "Enabled",
                            )?,
                        ),
                        (
                            "tailored".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\Privacy",
                                "TailoredExperiencesWithDiagnosticDataEnabled",
                            )?,
                        ),
                    ]),
                );
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
                    "Enabled",
                    0,
                )?;
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\Privacy",
                    "TailoredExperiencesWithDiagnosticDataEnabled",
                    0,
                )?;
                "Turned off Windows Advertising ID and tailored diagnostic profiling (verified)."
            }
            "disable_spotlight" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([
                        (
                            "lock_rot".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                                "RotatingLockScreenEnabled",
                            )?,
                        ),
                        (
                            "lock_ovl".into(),
                            Self::read_backup(
                                r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                                "RotatingLockScreenOverlayEnabled",
                            )?,
                        ),
                    ]),
                );
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                    "RotatingLockScreenEnabled",
                    0,
                )?;
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
                    "RotatingLockScreenOverlayEnabled",
                    0,
                )?;
                "Stopped Windows Spotlight lockscreen background downloads (verified)."
            }
            "disable_autoplay" => {
                Self::save_backup_if_missing(
                    &mut backups,
                    tweak_id,
                    HashMap::from([(
                        "autoplay".into(),
                        Self::read_backup(
                            r"Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers",
                            "DisableAutoplay",
                        )?,
                    )]),
                );
                Self::set_dword(
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers",
                    "DisableAutoplay",
                    1,
                )?;
                "Disabled AutoPlay popups (verified DisableAutoplay=1)."
            }
            _ => return Err(format!("Unknown optimization id: {tweak_id}")),
        };
        self.save_backups(&backups)?;
        Ok(msg.into())
    }

    pub fn revert(&self, tweak_id: &str) -> Result<String, String> {
        let mut backups = self.load_backups_checked()?;
        let Some(entries) = backups.get(tweak_id).cloned() else {
            return Err("No saved backup exists for this tweak.".into());
        };
        for item in entries.values() {
            Self::restore_backup(item)?;
        }
        if tweak_id == "disable_mouse_accel" {
            let speed = entries
                .get("speed")
                .and_then(|v| v.string_value.as_deref())
                .and_then(|s| s.parse().ok())
                .unwrap_or(1);
            let t1 = entries
                .get("t1")
                .and_then(|v| v.string_value.as_deref())
                .and_then(|s| s.parse().ok())
                .unwrap_or(6);
            let t2 = entries
                .get("t2")
                .and_then(|v| v.string_value.as_deref())
                .and_then(|s| s.parse().ok())
                .unwrap_or(10);
            Self::apply_mouse_params(t1, t2, speed)?;
        } else if tweak_id == "disable_animations" {
            let min_anim = entries
                .get("min_anim")
                .and_then(|v| v.string_value.as_deref())
                != Some("0");
            Self::apply_min_animation(min_anim)?;
        }
        backups.remove(tweak_id);
        self.save_backups(&backups)?;
        Ok("Restored and verified original Windows setting.".into())
    }

    pub fn set_high_performance_gpu(&self, exe_path: &str) -> Result<(), String> {
        if !exe_path.to_lowercase().ends_with(".exe") {
            return Err("Choose a valid .exe game file.".into());
        }
        let p = Path::new(exe_path);
        if !p.exists() {
            return Err("That executable file does not exist.".into());
        }
        let full = fs::canonicalize(p)
            .map(|c| {
                let s = c.to_string_lossy().into_owned();
                s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
            })
            .unwrap_or_else(|_| exe_path.to_string());
        Self::set_string(
            r"Software\Microsoft\DirectX\UserGpuPreferences",
            &full,
            "GpuPreference=2;",
        )
    }

    pub fn remove_gpu_preference(&self, exe_path: &str) -> Result<(), String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = match hkcu.open_subkey_with_flags(
            r"Software\Microsoft\DirectX\UserGpuPreferences",
            KEY_QUERY_VALUE | KEY_SET_VALUE,
        ) {
            Ok(k) => k,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("Could not open UserGpuPreferences: {e}")),
        };
        Self::delete_value_checked(&key, exe_path)
    }

    pub fn set_disable_fullscreen_optimizations(
        &self,
        exe_path: &str,
        disable: bool,
    ) -> Result<(), String> {
        if !exe_path.to_lowercase().ends_with(".exe") {
            return Err("Choose a valid .exe game file.".into());
        }
        const SUBKEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
        const FLAG: &str = "DISABLEDXMAXIMIZEDWINDOWEDMODE";
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(SUBKEY)
            .map_err(|e| format!("Could not open compatibility layers key: {e}"))?;
        let current = match key.get_value::<String, _>(exe_path) {
            Ok(v) => v,
            Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("Could not read compatibility layer value: {e}")),
        };
        let mut tokens: Vec<&str> = current
            .split_whitespace()
            .filter(|&t| t != "~" && !t.eq_ignore_ascii_case(FLAG))
            .collect();
        if disable {
            tokens.push(FLAG);
        }
        if tokens.is_empty() {
            Self::delete_value_checked(&key, exe_path)?;
        } else {
            let new_val = format!("~ {}", tokens.join(" "));
            key.set_value(exe_path, &new_val)
                .map_err(|e| format!("Failed to update compatibility layer: {e}"))?;
            let readback = key
                .get_value::<String, _>(exe_path)
                .map_err(|e| format!("Failed to verify compatibility layer write: {e}"))?;
            if readback != new_val {
                return Err(format!(
                    "Compatibility layer verification mismatch: expected '{new_val}', read back '{readback}'."
                ));
            }
        }
        Ok(())
    }

    fn save_backup_if_missing(
        backups: &mut HashMap<String, HashMap<String, RegistryBackupValue>>,
        id: &str,
        vals: HashMap<String, RegistryBackupValue>,
    ) {
        backups.entry(id.to_string()).or_insert(vals);
    }

    fn load_backups_checked(&self) -> Result<HashMap<String, HashMap<String, RegistryBackupValue>>, String> {
        if !self.backup_path.exists() {
            return Ok(HashMap::new());
        }
        let txt = fs::read_to_string(&self.backup_path)
            .map_err(|e| format!("Could not read '{}': {e}", self.backup_path.display()))?;
        if txt.trim().is_empty() {
            return Ok(HashMap::new());
        }
        serde_json::from_str(&txt)
            .map_err(|e| format!("Corrupt backup file '{}': {e}", self.backup_path.display()))
    }

    fn save_backups(
        &self,
        backups: &HashMap<String, HashMap<String, RegistryBackupValue>>,
    ) -> Result<(), String> {
        if let Some(parent) = self.backup_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create backup dir '{}': {e}", parent.display()))?;
        }
        let tmp = self.backup_path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(backups).map_err(|e| e.to_string())?;
        fs::write(&tmp, data).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &self.backup_path).map_err(|e| e.to_string())
    }

    fn read_backup(sub_key: &str, value_name: &str) -> Result<RegistryBackupValue, String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let k = match hkcu.open_subkey(sub_key) {
            Ok(k) => k,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Ok(RegistryBackupValue {
                    sub_key: sub_key.into(),
                    value_name: value_name.into(),
                    existed: false,
                    dword_value: None,
                    string_value: None,
                });
            }
            Err(e) => return Err(format!("Could not read backup for HKCU\\{sub_key}: {e}")),
        };
        if let Ok(d) = k.get_value::<u32, _>(value_name) {
            return Ok(RegistryBackupValue {
                sub_key: sub_key.into(),
                value_name: value_name.into(),
                existed: true,
                dword_value: Some(d),
                string_value: None,
            });
        }
        if let Ok(s) = k.get_value::<String, _>(value_name) {
            return Ok(RegistryBackupValue {
                sub_key: sub_key.into(),
                value_name: value_name.into(),
                existed: true,
                dword_value: None,
                string_value: Some(s),
            });
        }
        match k.get_raw_value(value_name) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(RegistryBackupValue {
                sub_key: sub_key.into(),
                value_name: value_name.into(),
                existed: false,
                dword_value: None,
                string_value: None,
            }),
            Err(e) => Err(format!(
                "Could not read backup value HKCU\\{sub_key}\\{value_name}: {e}"
            )),
            Ok(raw) => Err(format!(
                "Unsupported existing registry value type ({:?}) at HKCU\\{sub_key}\\{value_name}",
                raw.vtype
            )),
        }
    }

    fn delete_value_checked(k: &RegKey, value_name: &str) -> Result<(), String> {
        match k.delete_value(value_name) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Failed to delete registry value '{value_name}': {e}")),
        }
        match k.get_raw_value(value_name) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Post-delete readback check failed for '{value_name}': {e}")),
            Ok(_) => Err(format!("Registry value '{value_name}' still exists after delete.")),
        }
    }

    fn restore_backup(b: &RegistryBackupValue) -> Result<(), String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (k, _) = hkcu.create_subkey(&b.sub_key).map_err(|e| e.to_string())?;
        if !b.existed {
            return Self::delete_value_checked(&k, &b.value_name);
        }
        if let Some(d) = b.dword_value {
            k.set_value(&b.value_name, &d).map_err(|e| e.to_string())?;
            let actual = k
                .get_value::<u32, _>(&b.value_name)
                .map_err(|e| format!("Restore verification failed for {}: {e}", b.value_name))?;
            if actual != d {
                return Err(format!(
                    "Restore verification mismatch for {}: expected {d}, found {actual}",
                    b.value_name
                ));
            }
        } else if let Some(s) = &b.string_value {
            k.set_value(&b.value_name, s).map_err(|e| e.to_string())?;
            let actual = k
                .get_value::<String, _>(&b.value_name)
                .map_err(|e| format!("Restore verification failed for {}: {e}", b.value_name))?;
            if &actual != s {
                return Err(format!(
                    "Restore verification mismatch for {}: expected '{s}', found '{actual}'",
                    b.value_name
                ));
            }
        }
        Ok(())
    }

    fn read_dword_checked(sub: &str, name: &str) -> Result<Option<u32>, String> {
        let key = match RegKey::predef(HKEY_CURRENT_USER).open_subkey(sub) {
            Ok(k) => k,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("HKCU\\{sub}: {e}")),
        };
        match key.get_value::<u32, _>(name) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("HKCU\\{sub}\\{name}: {e}")),
        }
    }

    fn read_string_checked(sub: &str, name: &str) -> Result<Option<String>, String> {
        let key = match RegKey::predef(HKEY_CURRENT_USER).open_subkey(sub) {
            Ok(k) => k,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("HKCU\\{sub}: {e}")),
        };
        match key.get_value::<String, _>(name) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("HKCU\\{sub}\\{name}: {e}")),
        }
    }

    fn read_string(sub: &str, name: &str) -> Option<String> {
        Self::read_string_checked(sub, name).ok().flatten()
    }

    fn set_dword(sub: &str, name: &str, val: u32) -> Result<(), String> {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(sub)
            .map_err(|e| format!("Failed to open/create HKCU\\{sub}: {e}"))?;
        k.set_value(name, &val)
            .map_err(|e| format!("Failed to write HKCU\\{sub}\\{name}: {e}"))?;
        let actual = k
            .get_value::<u32, _>(name)
            .map_err(|e| format!("Post-write readback failed for HKCU\\{sub}\\{name}: {e}"))?;
        if actual != val {
            return Err(format!(
                "Verification failed for HKCU\\{sub}\\{name}: expected {val}, read back {actual}."
            ));
        }
        Ok(())
    }

    fn set_string(sub: &str, name: &str, val: &str) -> Result<(), String> {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(sub)
            .map_err(|e| format!("Failed to open/create HKCU\\{sub}: {e}"))?;
        k.set_value(name, &val)
            .map_err(|e| format!("Failed to write HKCU\\{sub}\\{name}: {e}"))?;
        let actual = k
            .get_value::<String, _>(name)
            .map_err(|e| format!("Post-write readback failed for HKCU\\{sub}\\{name}: {e}"))?;
        if actual != val {
            return Err(format!(
                "Verification failed for HKCU\\{sub}\\{name}: expected '{val}', read back '{actual}'."
            ));
        }
        Ok(())
    }

    fn apply_mouse_params(t1: i32, t2: i32, speed: i32) -> Result<(), String> {
        let mut params = [t1, t2, speed];
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_SETMOUSE,
                0,
                params.as_mut_ptr() as *mut _,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!("SystemParametersInfoW(SPI_SETMOUSE) failed: {err}"));
        }
        let mut check = [-1i32; 3];
        let read_ok = unsafe {
            SystemParametersInfoW(SPI_GETMOUSE, 0, check.as_mut_ptr() as *mut _, 0)
        };
        if read_ok != 0 && check != [t1, t2, speed] {
            return Err(format!(
                "SPI_GETMOUSE verification mismatch: expected {:?}, got {:?}",
                [t1, t2, speed],
                check
            ));
        }
        Ok(())
    }

    fn apply_min_animation(enable: bool) -> Result<(), String> {
        let mut anim = ANIMATIONINFO {
            cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32,
            iMinAnimate: if enable { 1 } else { 0 },
        };
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_SETANIMATION,
                anim.cbSize,
                &mut anim as *mut _ as *mut _,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!("SystemParametersInfoW(SPI_SETANIMATION) failed: {err}"));
        }
        Ok(())
    }

    fn read_game_mode(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let res = Self::read_dword_checked(r"Software\Microsoft\GameBar", "AutoGameModeEnabled");
        let (val, err) = match res {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        let opt = val == Some(1);
        TweakState {
            id: "game_mode",
            name: "Windows Game Mode",
            category: "Gaming",
            target_path: Self::target_path_for("game_mode"),
            description: "Prioritizes your active game and pauses Windows Update restarts while playing.",
            benefit: "Steadier frame pacing with fewer background interruptions.",
            downside: "Rare older overlays prefer it off (1-click restore).",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else if val == Some(0) {
                "Off".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("game_mode"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_game_dvr(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let r1 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
            "AppCaptureEnabled",
        );
        let r2 = Self::read_dword_checked(r"System\GameConfigStore", "GameDVR_Enabled");
        let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
        let opt = r1.ok().flatten() == Some(0) && r2.ok().flatten() == Some(0);
        TweakState {
            id: "disable_game_dvr",
            name: "Turn Off Background Recording (Game DVR)",
            category: "Gaming",
            target_path: Self::target_path_for("disable_game_dvr"),
            description: "Stops Xbox Game Bar from continuously buffering gameplay video in the background.",
            benefit: "Frees GPU/CPU encoder headroom and cuts micro-stutters.",
            downside: "Disables passive Win+Alt+G background clip recording.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Recording On".into()
            },
            can_revert: b.contains_key("disable_game_dvr"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_windowed_opt(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let res = Self::read_string_checked(
            r"Software\Microsoft\DirectX\UserGpuPreferences",
            "DirectXUserGlobalSettings",
        );
        let (raw, err) = match res {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        let opt = raw
            .as_deref()
            .is_some_and(|s| s.to_lowercase().contains("swapeffectupgradeenable=1"));
        TweakState {
            id: "windowed_opt",
            name: "Low-Latency Windowed Games",
            category: "Display",
            target_path: Self::target_path_for("windowed_opt"),
            description: "Upgrades DX10/DX11 borderless and windowed games to flip-model presentation.",
            benefit: "Lower input delay and smoother VRR/G-Sync in borderless mode.",
            downside: "Minimal risk; restore anytime if a legacy game flickers.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("windowed_opt"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_mouse_accel(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let res = Self::read_string_checked(r"Control Panel\Mouse", "MouseSpeed");
        let (speed, err) = match res {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        let opt = speed.as_deref() == Some("0");
        TweakState {
            id: "disable_mouse_accel",
            name: "Raw 1:1 Mouse Aim (No Acceleration)",
            category: "Input",
            target_path: Self::target_path_for("disable_mouse_accel"),
            description: "Disables Windows 'Enhance pointer precision' and applies raw tracking immediately.",
            benefit: "Consistent 1:1 muscle-memory aim on desktop and older games.",
            downside: "Cursor won't speed up artificially on fast flicks.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Accel On".into()
            },
            can_revert: b.contains_key("disable_mouse_accel"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_sticky_keys(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let r1 = Self::read_string_checked(r"Control Panel\Accessibility\StickyKeys", "Flags");
        let r2 = Self::read_string_checked(
            r"Control Panel\Accessibility\Keyboard Response",
            "Flags",
        );
        let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
        let opt = r1.ok().flatten().as_deref() == Some("506")
            && r2.ok().flatten().as_deref() == Some("122");
        TweakState {
            id: "disable_sticky_keys",
            name: "Block Sticky & Filter Key Popups",
            category: "Input",
            target_path: Self::target_path_for("disable_sticky_keys"),
            description: "Stops Windows from popping up Sticky or Filter Keys dialogs on 5x Shift.",
            benefit: "Prevents accidental Alt-Tab / game minimize mid-fight.",
            downside: "Keyboard accessibility shortcut triggers are turned off.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("disable_sticky_keys"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_gamebar_tips(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let r1 = Self::read_dword_checked(r"Software\Microsoft\GameBar", "ShowStartupPanel");
        let r2 =
            Self::read_dword_checked(r"Software\Microsoft\GameBar", "UseNexusForGameBarEnabled");
        let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
        let opt = r1.ok().flatten() == Some(0) && r2.ok().flatten() == Some(0);
        TweakState {
            id: "hide_gamebar_tips",
            name: "Silence Game Bar Launch Popups",
            category: "Gaming",
            target_path: Self::target_path_for("hide_gamebar_tips"),
            description: "Hides 'Press Win+G' banners and controller Guide button overlay triggers.",
            benefit: "Cleaner game launches with zero overlay interruptions.",
            downside: "Controller Guide button won't open Game Bar.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("hide_gamebar_tips"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_animations(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let r1 = Self::read_string_checked(r"Control Panel\Desktop\WindowMetrics", "MinAnimate");
        let r2 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            "TaskbarAnimations",
        );
        let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
        let opt = r1.ok().flatten().as_deref() == Some("0") && r2.ok().flatten() == Some(0);
        TweakState {
            id: "disable_animations",
            name: "Snappy Windows & Instant Alt-Tab",
            category: "Visuals",
            target_path: Self::target_path_for("disable_animations"),
            description: "Turns off window minimize/restore and taskbar animations.",
            benefit: "Faster Alt-Tab switching and instant desktop responsiveness.",
            downside: "Windows minimize/appear instantly without zoom animations.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("disable_animations"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: false,
            error_note: err,
        }
    }

    fn read_transparency(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let res = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "EnableTransparency",
        );
        let (val, err) = match res {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        let opt = val == Some(0);
        TweakState {
            id: "disable_transparency",
            name: "Solid UI (Turn Off Blur Transparency)",
            category: "Visuals",
            target_path: Self::target_path_for("disable_transparency"),
            description: "Disables translucent acrylic blur behind taskbar, Start menu, and windows.",
            benefit: "Reduces Desktop Window Manager (DWM) GPU and VRAM overhead.",
            downside: "Taskbar and Start use clean solid colors instead of blur.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Blur On".into()
            },
            can_revert: b.contains_key("disable_transparency"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: false,
            error_note: err,
        }
    }

    fn read_bg_apps(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let r1 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
            "GlobalUserDisabled",
        );
        let r2 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "SubscribedContent-338389Enabled",
        );
        let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
        let opt = r1.ok().flatten() == Some(1) && r2.ok().flatten() == Some(0);
        TweakState {
            id: "reduce_bg_apps",
            name: "Pause Background Store Apps & Tips",
            category: "Background",
            target_path: Self::target_path_for("reduce_bg_apps"),
            description: "Stops unused Microsoft Store apps from waking up in the background.",
            benefit: "Cuts background CPU spikes, disk activity, and idle RAM.",
            downside: "Store apps only refresh when you open them.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("reduce_bg_apps"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_local_search(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let r1 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\Search",
            "BingSearchEnabled",
        );
        let r2 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\SearchSettings",
            "IsDynamicSearchBoxEnabled",
        );
        let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
        let opt = r1.ok().flatten() == Some(0) && r2.ok().flatten() == Some(0);
        TweakState {
            id: "local_search_only",
            name: "Instant Local Start Search",
            category: "Background",
            target_path: Self::target_path_for("local_search_only"),
            description: "Disables Bing web suggestions and trending highlights in Start search.",
            benefit: "Start menu finds local apps/games faster with less traffic.",
            downside: "Start Search only searches your PC (no Bing web results).",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("local_search_only"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_widgets(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let res = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            "TaskbarDa",
        );
        let (val, err) = match res {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        let opt = val == Some(0);
        TweakState {
            id: "disable_widgets",
            name: "Turn Off Taskbar Widgets & News Feed",
            category: "Background",
            target_path: Self::target_path_for("disable_widgets"),
            description: "Stops Windows Widgets / MSN news background host from holding memory.",
            benefit: "Frees idle background RAM and web traffic.",
            downside: "Hides the taskbar weather/widgets button.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("disable_widgets"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_ad_privacy(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let r1 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
            "Enabled",
        );
        let r2 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\Privacy",
            "TailoredExperiencesWithDiagnosticDataEnabled",
        );
        let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
        let opt = r1.ok().flatten() == Some(0) && r2.ok().flatten() == Some(0);
        TweakState {
            id: "disable_ad_privacy",
            name: "Disable Ad Tracking & Tailored Tips",
            category: "Privacy",
            target_path: Self::target_path_for("disable_ad_privacy"),
            description: "Turns off Windows Advertising ID and diagnostic data personalization.",
            benefit: "Stops background ad profiling without affecting any apps.",
            downside: "No personalized Windows recommendations.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("disable_ad_privacy"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_spotlight(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let r1 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "RotatingLockScreenEnabled",
        );
        let r2 = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            "RotatingLockScreenOverlayEnabled",
        );
        let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
        let opt = r1.ok().flatten() == Some(0) && r2.ok().flatten() == Some(0);
        TweakState {
            id: "disable_spotlight",
            name: "Stop Lock Screen Spotlight Downloads",
            category: "Background",
            target_path: Self::target_path_for("disable_spotlight"),
            description: "Stops Windows from downloading rotating lockscreen photos and tips.",
            benefit: "Prevents surprise background image/promo downloads.",
            downside: "Lock screen uses a static wallpaper instead of Spotlight.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("disable_spotlight"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }

    fn read_autoplay(b: &HashMap<String, HashMap<String, RegistryBackupValue>>) -> TweakState {
        let res = Self::read_dword_checked(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers",
            "DisableAutoplay",
        );
        let (val, err) = match res {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        let opt = val == Some(1);
        TweakState {
            id: "disable_autoplay",
            name: "Block USB AutoPlay Popups",
            category: "Input",
            target_path: Self::target_path_for("disable_autoplay"),
            description: "Prevents AutoPlay dialogs when USB devices or controllers reconnect.",
            benefit: "Protects fullscreen games from unexpected focus loss.",
            downside: "Open File Explorer manually when plugging in USB drives.",
            is_optimized: opt,
            current_label: if err.is_some() {
                "Error".into()
            } else if opt {
                "Applied".into()
            } else {
                "Default".into()
            },
            can_revert: b.contains_key("disable_autoplay"),
            is_advanced: false,
            requires_admin: false,
            is_available: true,
            is_balanced_safe: true,
            error_note: err,
        }
    }
}

impl Default for WindowsTweaksClient {
    fn default() -> Self {
        Self::new()
    }
}

pub struct AdvancedTweaksClient {
    backup_path: PathBuf,
}

impl AdvancedTweaksClient {
    pub fn new() -> Self {
        Self {
            backup_path: gametune_data_dir().join("advanced-backups.json"),
        }
    }

    pub fn saved_backup_count(&self) -> usize {
        self.load_backups_checked().map(|m| m.len()).unwrap_or(0)
    }

    pub fn target_path_for(spec: &crate::domain::AdvancedTweakSpec) -> String {
        match spec.kind {
            AdvancedTweakKind::ServiceDisable => {
                format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{}\Start", spec.target_name)
            }
            AdvancedTweakKind::NetworkThrottling => {
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\NetworkThrottlingIndex".into()
            }
            AdvancedTweakKind::GamePriority => {
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games".into()
            }
            AdvancedTweakKind::HibernateOff => {
                r"powercfg.exe /h + HKLM\SYSTEM\CurrentControlSet\Control\Power\HibernateEnabled".into()
            }
        }
    }

    pub fn read_all(&self) -> Vec<TweakState> {
        let (backups, backup_err) = match self.load_backups_checked() {
            Ok(b) => (b, None),
            Err(e) => (HashMap::new(), Some(format!("Backup file error: {e}"))),
        };
        AdvancedTweakCatalog::ALL
            .iter()
            .map(|spec| {
                let mut state = Self::read_one(spec, &backups);
                if let Some(ref err) = backup_err {
                    if state.error_note.is_none() {
                        state.error_note = Some(err.clone());
                    }
                }
                state
            })
            .collect()
    }

    pub fn apply(&self, id: &str) -> Result<String, String> {
        let spec = AdvancedTweakCatalog::find(id)
            .ok_or_else(|| "Unknown advanced optimization id.".to_string())?;
        if spec.kind == AdvancedTweakKind::ServiceDisable
            && AdvancedTweakCatalog::is_protected_service(spec.target_name)
        {
            return Err("Protected Windows services cannot be modified.".into());
        }
        let mut backups = self.load_backups_checked()?;
        let prior = Self::capture_prior_value(spec)?;
        Self::run_elevated_or_direct("apply", id, Some(&prior))?;
        backups.entry(id.to_string()).or_insert(prior);
        self.save_backups(&backups)?;
        Ok(format!("Applied and verified '{}'.", spec.name))
    }

    pub fn revert(&self, id: &str) -> Result<String, String> {
        let spec = AdvancedTweakCatalog::find(id)
            .ok_or_else(|| "Unknown advanced optimization id.".to_string())?;
        let mut backups = self.load_backups_checked()?;
        let prior = backups
            .get(id)
            .cloned()
            .unwrap_or_else(|| Self::safe_default_prior(spec));
        Self::run_elevated_or_direct("revert", id, Some(&prior))?;
        backups.remove(id);
        self.save_backups(&backups)?;
        Ok(format!("Restored and verified '{}'.", spec.name))
    }

    pub fn execute_elevated_from_cli(args: &[String]) -> i32 {
        if args.len() < 4 || args[1] != "--advanced" {
            return 2;
        }
        let mode = &args[2];
        let id = &args[3];
        let prior = args.get(4).map(String::as_str);
        let err_path = gametune_data_dir().join("last-elevated-error.txt");
        if err_path.exists() {
            if let Err(e) = fs::remove_file(&err_path) {
                eprintln!("Warning: could not remove stale elevated error log: {e}");
            }
        }
        match Self::execute_allowlisted_action(mode, id, prior) {
            Ok(()) => 0,
            Err(e) => {
                if let Some(parent) = err_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Err(write_err) = fs::write(&err_path, &e) {
                    eprintln!("Error: {e} (also failed writing error file: {write_err})");
                } else {
                    eprintln!("{e}");
                }
                1
            }
        }
    }

    fn run_elevated_or_direct(
        mode: &str,
        id: &str,
        prior_value: Option<&str>,
    ) -> Result<(), String> {
        let spec = AdvancedTweakCatalog::find(id)
            .ok_or_else(|| "Unknown advanced optimization id.".to_string())?;
        if is_current_process_elevated() {
            Self::execute_allowlisted_action(mode, id, prior_value)?;
            return Self::verify_live_state(spec, mode == "apply", prior_value);
        }
        let err_path = gametune_data_dir().join("last-elevated-error.txt");
        if err_path.exists() {
            fs::remove_file(&err_path).map_err(|e| {
                format!("Could not clear prior elevated error status '{}': {e}", err_path.display())
            })?;
        }
        let exe = std::env::current_exe()
            .map_err(|e| format!("Could not locate GameTune executable for elevation: {e}"))?;
        let exe_escaped = exe.to_string_lossy().replace('\'', "''");
        let mode_esc = mode.replace('\'', "''");
        let id_esc = id.replace('\'', "''");
        let prior_esc = prior_value.unwrap_or("default").replace('\'', "''");
        let ps_cmd = format!(
            "$p = Start-Process -FilePath '{exe_escaped}' -ArgumentList '--advanced','{mode_esc}','{id_esc}','{prior_esc}' -Verb RunAs -Wait -PassThru -WindowStyle Hidden; if (-not $p) {{ exit 1223 }}; exit $p.ExitCode"
        );
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Could not launch elevation helper: {e}"))?;
        if !out.status.success() {
            let child_err = fs::read_to_string(&err_path)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if let Some(msg) = child_err {
                return Err(msg);
            }
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if stderr.to_lowercase().contains("canceled") || stderr.to_lowercase().contains("cancelled") {
                return Err("Administrator UAC prompt was canceled. Nothing was changed.".into());
            }
            if !stderr.is_empty() {
                return Err(format!("Elevated execution failed: {stderr}"));
            }
            return Err(format!(
                "Elevated helper failed with exit code {:?}.",
                out.status.code()
            ));
        }
        Self::verify_live_state(spec, mode == "apply", prior_value)
    }

    fn execute_allowlisted_action(
        mode: &str,
        id: &str,
        prior_value: Option<&str>,
    ) -> Result<(), String> {
        let spec = AdvancedTweakCatalog::find(id)
            .ok_or_else(|| "Unknown optimization id.".to_string())?;
        if mode != "apply" && mode != "revert" {
            return Err("Unsupported mode.".into());
        }
        match spec.kind {
            AdvancedTweakKind::ServiceDisable => {
                if AdvancedTweakCatalog::is_protected_service(spec.target_name) {
                    return Err("Protected service.".into());
                }
                if mode == "apply" {
                    // 1062 = already stopped; 1051 = dependents running (Start=4 still prevents next-boot launch).
                    Self::run_cmd("sc.exe", &["stop", spec.target_name], &[1062, 1051])?;
                    Self::run_cmd(
                        "sc.exe",
                        &["config", spec.target_name, "start=", "disabled"],
                        &[],
                    )?;
                } else {
                    let start_mode = match prior_value {
                        Some("2") => "auto",
                        _ => "demand",
                    };
                    Self::run_cmd(
                        "sc.exe",
                        &["config", spec.target_name, "start=", start_mode],
                        &[],
                    )?;
                    if start_mode == "auto" {
                        Self::run_cmd("sc.exe", &["start", spec.target_name], &[1056])?;
                    }
                }
            }
            AdvancedTweakKind::NetworkThrottling => {
                let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
                let (k, _) = hklm
                    .create_subkey(
                        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                    )
                    .map_err(|e| format!("Failed opening Multimedia\\SystemProfile: {e}"))?;
                if mode == "apply" {
                    k.set_value("NetworkThrottlingIndex", &0xFFFF_FFFFu32)
                        .map_err(|e| format!("Failed setting NetworkThrottlingIndex: {e}"))?;
                } else if prior_value == Some(ABSENT_SENTINEL) {
                    Self::delete_hklm_value_checked(&k, "NetworkThrottlingIndex")?;
                } else {
                    let val: u32 = prior_value.and_then(|s| s.parse().ok()).unwrap_or(10);
                    k.set_value("NetworkThrottlingIndex", &val)
                        .map_err(|e| format!("Failed restoring NetworkThrottlingIndex: {e}"))?;
                }
            }
            AdvancedTweakKind::GamePriority => {
                let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
                let (sys, _) = hklm
                    .create_subkey(
                        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                    )
                    .map_err(|e| format!("Failed opening Multimedia\\SystemProfile: {e}"))?;
                let (games, _) = hklm
                    .create_subkey(
                        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games",
                    )
                    .map_err(|e| format!("Failed opening Tasks\\Games: {e}"))?;
                if mode == "apply" {
                    sys.set_value("SystemResponsiveness", &10u32)
                        .map_err(|e| format!("Failed setting SystemResponsiveness: {e}"))?;
                    games
                        .set_value("GPU Priority", &8u32)
                        .map_err(|e| format!("Failed setting GPU Priority: {e}"))?;
                    games
                        .set_value("Priority", &6u32)
                        .map_err(|e| format!("Failed setting Priority: {e}"))?;
                    games
                        .set_value("Scheduling Category", &"High")
                        .map_err(|e| format!("Failed setting Scheduling Category: {e}"))?;
                } else {
                    let parsed = Self::parse_game_priority_backup(prior_value);
                    Self::restore_optional_dword(&sys, "SystemResponsiveness", parsed.resp)?;
                    Self::restore_optional_dword(&games, "GPU Priority", parsed.gpu)?;
                    Self::restore_optional_dword(&games, "Priority", parsed.prio)?;
                    Self::restore_optional_string(&games, "Scheduling Category", parsed.cat.as_deref())?;
                }
            }
            AdvancedTweakKind::HibernateOff => {
                Self::run_cmd(
                    "powercfg.exe",
                    &["/h", if mode == "apply" { "off" } else { "on" }],
                    &[],
                )?;
            }
        }
        Self::verify_live_state(spec, mode == "apply", prior_value)
    }

    fn verify_live_state(
        spec: &crate::domain::AdvancedTweakSpec,
        mode_is_apply: bool,
        prior_value: Option<&str>,
    ) -> Result<(), String> {
        match spec.kind {
            AdvancedTweakKind::ServiceDisable => {
                let start = Self::read_service_start_checked(spec.target_name)?;
                let want_revert = match prior_value {
                    Some("2") => Some(2),
                    Some("3") => Some(3),
                    _ => Some(3),
                };
                verify_advanced_state_matches(spec.kind, mode_is_apply, start, None, want_revert)
            }
            AdvancedTweakKind::NetworkThrottling => {
                let val = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                    "NetworkThrottlingIndex",
                )?;
                let want_revert = if prior_value == Some(ABSENT_SENTINEL) {
                    None
                } else {
                    Some(prior_value.and_then(|s| s.parse().ok()).unwrap_or(10))
                };
                verify_advanced_state_matches(spec.kind, mode_is_apply, val, None, want_revert)
            }
            AdvancedTweakKind::GamePriority => {
                let resp = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                    "SystemResponsiveness",
                )?;
                let prio = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games",
                    "Priority",
                )?;
                let want_resp = if mode_is_apply {
                    None
                } else {
                    Self::parse_game_priority_backup(prior_value).resp
                };
                verify_advanced_state_matches(spec.kind, mode_is_apply, resp, prio, want_resp)
            }
            AdvancedTweakKind::HibernateOff => {
                let hib = Self::read_hklm_dword_checked(
                    r"SYSTEM\CurrentControlSet\Control\Power",
                    "HibernateEnabled",
                )?;
                let want_revert = if prior_value == Some(ABSENT_SENTINEL) {
                    Some(1)
                } else {
                    prior_value.and_then(|s| s.parse().ok()).or(Some(1))
                };
                verify_advanced_state_matches(spec.kind, mode_is_apply, hib, None, want_revert)
            }
        }
    }

    fn read_one(
        spec: &crate::domain::AdvancedTweakSpec,
        backups: &HashMap<String, String>,
    ) -> TweakState {
        let has_backup = backups.contains_key(spec.id);
        let target_path: &'static str = match spec.kind {
            AdvancedTweakKind::ServiceDisable => match spec.target_name {
                "SysMain" => r"HKLM\SYSTEM\CurrentControlSet\Services\SysMain\Start",
                "WSearch" => r"HKLM\SYSTEM\CurrentControlSet\Services\WSearch\Start",
                "DiagTrack" => r"HKLM\SYSTEM\CurrentControlSet\Services\DiagTrack\Start",
                "Spooler" => r"HKLM\SYSTEM\CurrentControlSet\Services\Spooler\Start",
                "MapsBroker" => r"HKLM\SYSTEM\CurrentControlSet\Services\MapsBroker\Start",
                "RetailDemo" => r"HKLM\SYSTEM\CurrentControlSet\Services\RetailDemo\Start",
                "RemoteRegistry" => r"HKLM\SYSTEM\CurrentControlSet\Services\RemoteRegistry\Start",
                _ => r"HKLM\SYSTEM\CurrentControlSet\Services",
            },
            AdvancedTweakKind::NetworkThrottling => {
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\NetworkThrottlingIndex"
            }
            AdvancedTweakKind::GamePriority => {
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games"
            }
            AdvancedTweakKind::HibernateOff => {
                r"HKLM\SYSTEM\CurrentControlSet\Control\Power\HibernateEnabled + powercfg /h"
            }
        };
        match spec.kind {
            AdvancedTweakKind::ServiceDisable => {
                let res = Self::read_service_start_checked(spec.target_name);
                match res {
                    Err(err) => TweakState {
                        id: spec.id,
                        name: spec.name,
                        category: spec.category,
                        target_path,
                        description: spec.improves,
                        benefit: spec.improves,
                        downside: spec.disables,
                        is_optimized: false,
                        current_label: "Error".into(),
                        can_revert: has_backup,
                        is_advanced: true,
                        requires_admin: true,
                        is_available: true,
                        is_balanced_safe: false,
                        error_note: Some(err),
                    },
                    Ok(None) => TweakState {
                        id: spec.id,
                        name: spec.name,
                        category: spec.category,
                        target_path,
                        description: spec.improves,
                        benefit: spec.improves,
                        downside: spec.disables,
                        is_optimized: false,
                        current_label: "Unavailable".into(),
                        can_revert: false,
                        is_advanced: true,
                        requires_admin: true,
                        is_available: false,
                        is_balanced_safe: false,
                        error_note: None,
                    },
                    Ok(Some(s)) => {
                        let disabled = s == 4;
                        let label = match s {
                            2 => "Automatic",
                            3 => "Manual",
                            4 => "Disabled",
                            _ => "Unknown",
                        };
                        TweakState {
                            id: spec.id,
                            name: spec.name,
                            category: spec.category,
                            target_path,
                            description: spec.improves,
                            benefit: spec.improves,
                            downside: spec.disables,
                            is_optimized: disabled,
                            current_label: label.into(),
                            can_revert: has_backup || disabled,
                            is_advanced: true,
                            requires_admin: true,
                            is_available: true,
                            is_balanced_safe: false,
                            error_note: None,
                        }
                    }
                }
            }
            AdvancedTweakKind::NetworkThrottling => {
                let res = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                    "NetworkThrottlingIndex",
                );
                let (val, err) = match res {
                    Ok(v) => (v, None),
                    Err(e) => (None, Some(e)),
                };
                let opt = val == Some(0xFFFF_FFFF);
                TweakState {
                    id: spec.id,
                    name: spec.name,
                    category: spec.category,
                    target_path,
                    description: spec.improves,
                    benefit: spec.improves,
                    downside: spec.disables,
                    is_optimized: opt,
                    current_label: if err.is_some() {
                        "Error".into()
                    } else if opt {
                        "Applied".into()
                    } else {
                        "Default (10)".into()
                    },
                    can_revert: has_backup || opt,
                    is_advanced: true,
                    requires_admin: true,
                    is_available: true,
                    is_balanced_safe: false,
                    error_note: err,
                }
            }
            AdvancedTweakKind::GamePriority => {
                let r1 = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                    "SystemResponsiveness",
                );
                let r2 = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games",
                    "Priority",
                );
                let err = r1.as_ref().err().cloned().or_else(|| r2.as_ref().err().cloned());
                let opt = r1.ok().flatten().is_some_and(|r| r <= 10)
                    && r2.ok().flatten().is_some_and(|p| p >= 6);
                TweakState {
                    id: spec.id,
                    name: spec.name,
                    category: spec.category,
                    target_path,
                    description: spec.improves,
                    benefit: spec.improves,
                    downside: spec.disables,
                    is_optimized: opt,
                    current_label: if err.is_some() {
                        "Error".into()
                    } else if opt {
                        "Applied".into()
                    } else {
                        "Default".into()
                    },
                    can_revert: has_backup || opt,
                    is_advanced: true,
                    requires_admin: true,
                    is_available: true,
                    is_balanced_safe: false,
                    error_note: err,
                }
            }
            AdvancedTweakKind::HibernateOff => {
                let res = Self::read_hklm_dword_checked(
                    r"SYSTEM\CurrentControlSet\Control\Power",
                    "HibernateEnabled",
                );
                let (hib, err) = match res {
                    Ok(v) => (v, None),
                    Err(e) => (None, Some(e)),
                };
                let opt = hib == Some(0);
                TweakState {
                    id: spec.id,
                    name: spec.name,
                    category: spec.category,
                    target_path,
                    description: spec.improves,
                    benefit: spec.improves,
                    downside: spec.disables,
                    is_optimized: opt,
                    current_label: if err.is_some() {
                        "Error".into()
                    } else if opt {
                        "Disabled".into()
                    } else {
                        "Enabled".into()
                    },
                    can_revert: has_backup || opt,
                    is_advanced: true,
                    requires_admin: true,
                    is_available: true,
                    is_balanced_safe: false,
                    error_note: err,
                }
            }
        }
    }

    fn capture_prior_value(spec: &crate::domain::AdvancedTweakSpec) -> Result<String, String> {
        match spec.kind {
            AdvancedTweakKind::ServiceDisable => {
                let val = Self::read_service_start_checked(spec.target_name)?
                    .ok_or_else(|| format!("Service '{}' does not exist on this PC.", spec.target_name))?;
                Ok(val.to_string())
            }
            AdvancedTweakKind::NetworkThrottling => Ok(Self::read_hklm_dword_checked(
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                "NetworkThrottlingIndex",
            )?
            .map_or_else(|| ABSENT_SENTINEL.to_string(), |v| v.to_string())),
            AdvancedTweakKind::GamePriority => {
                let resp = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                    "SystemResponsiveness",
                )?;
                let gpu = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games",
                    "GPU Priority",
                )?;
                let prio = Self::read_hklm_dword_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games",
                    "Priority",
                )?;
                let cat = Self::read_hklm_string_checked(
                    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games",
                    "Scheduling Category",
                )?;
                Ok(format!(
                    "resp={};gpu={};prio={};cat={}",
                    resp.map_or_else(|| ABSENT_SENTINEL.into(), |v| v.to_string()),
                    gpu.map_or_else(|| ABSENT_SENTINEL.into(), |v| v.to_string()),
                    prio.map_or_else(|| ABSENT_SENTINEL.into(), |v| v.to_string()),
                    cat.unwrap_or_else(|| ABSENT_SENTINEL.into())
                ))
            }
            AdvancedTweakKind::HibernateOff => Ok(Self::read_hklm_dword_checked(
                r"SYSTEM\CurrentControlSet\Control\Power",
                "HibernateEnabled",
            )?
            .map_or_else(|| ABSENT_SENTINEL.to_string(), |v| v.to_string())),
        }
    }

    fn safe_default_prior(spec: &crate::domain::AdvancedTweakSpec) -> String {
        match spec.kind {
            AdvancedTweakKind::ServiceDisable => {
                if matches!(spec.target_name, "SysMain" | "WSearch" | "Spooler") {
                    "2".into()
                } else {
                    "3".into()
                }
            }
            AdvancedTweakKind::NetworkThrottling => "10".into(),
            AdvancedTweakKind::GamePriority => "resp=20;gpu=8;prio=2;cat=Medium".into(),
            AdvancedTweakKind::HibernateOff => "1".into(),
        }
    }

    fn read_service_start_checked(service_name: &str) -> Result<Option<u32>, String> {
        Self::read_hklm_dword_checked(
            &format!(r"SYSTEM\CurrentControlSet\Services\{service_name}"),
            "Start",
        )
    }

    fn read_hklm_dword_checked(sub: &str, name: &str) -> Result<Option<u32>, String> {
        let key = match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(sub) {
            Ok(k) => k,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("HKLM\\{sub}: {e}")),
        };
        match key.get_value::<u32, _>(name) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("HKLM\\{sub}\\{name}: {e}")),
        }
    }

    fn read_hklm_string_checked(sub: &str, name: &str) -> Result<Option<String>, String> {
        let key = match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(sub) {
            Ok(k) => k,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("HKLM\\{sub}: {e}")),
        };
        match key.get_value::<String, _>(name) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("HKLM\\{sub}\\{name}: {e}")),
        }
    }

    fn delete_hklm_value_checked(k: &RegKey, name: &str) -> Result<(), String> {
        match k.delete_value(name) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Failed deleting HKLM value '{name}': {e}")),
        }
        match k.get_raw_value(name) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Verification failed deleting '{name}': {e}")),
            Ok(_) => Err(format!("HKLM value '{name}' still exists after delete.")),
        }
    }

    fn restore_optional_dword(k: &RegKey, name: &str, val: Option<u32>) -> Result<(), String> {
        match val {
            Some(v) => k
                .set_value(name, &v)
                .map_err(|e| format!("Failed restoring {name}: {e}")),
            None => Self::delete_hklm_value_checked(k, name),
        }
    }

    fn restore_optional_string(k: &RegKey, name: &str, val: Option<&str>) -> Result<(), String> {
        match val {
            Some(s) => k
                .set_value(name, &s)
                .map_err(|e| format!("Failed restoring {name}: {e}")),
            None => Self::delete_hklm_value_checked(k, name),
        }
    }

    fn parse_game_priority_backup(raw: Option<&str>) -> GamePriorityBackup {
        let Some(s) = raw else {
            return GamePriorityBackup {
                resp: Some(20),
                gpu: Some(8),
                prio: Some(2),
                cat: Some("Medium".into()),
            };
        };
        if let Ok(single) = s.trim().parse::<u32>() {
            return GamePriorityBackup {
                resp: Some(single),
                gpu: Some(8),
                prio: Some(2),
                cat: Some("Medium".into()),
            };
        }
        let mut out = GamePriorityBackup {
            resp: Some(20),
            gpu: Some(8),
            prio: Some(2),
            cat: Some("Medium".into()),
        };
        for part in s.split(';') {
            if let Some((k, v)) = part.split_once('=') {
                match k {
                    "resp" => {
                        out.resp = if v == ABSENT_SENTINEL { None } else { v.parse().ok() };
                    }
                    "gpu" => {
                        out.gpu = if v == ABSENT_SENTINEL { None } else { v.parse().ok() };
                    }
                    "prio" => {
                        out.prio = if v == ABSENT_SENTINEL { None } else { v.parse().ok() };
                    }
                    "cat" => {
                        out.cat = if v == ABSENT_SENTINEL {
                            None
                        } else {
                            Some(v.to_string())
                        };
                    }
                    _ => {}
                }
            }
        }
        out
    }

    fn run_cmd(file: &str, args: &[&str], ignore_codes: &[i32]) -> Result<(), String> {
        let out = Command::new(file)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Could not start {file}: {e}"))?;
        let code = out.status.code().unwrap_or(-1);
        if code != 0 && !ignore_codes.contains(&code) {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let extra = if !stderr.is_empty() {
                stderr
            } else {
                stdout
            };
            return Err(if extra.is_empty() {
                format!("{file} exited with code {code}.")
            } else {
                format!("{file} failed (code {code}): {extra}")
            });
        }
        Ok(())
    }

    fn load_backups_checked(&self) -> Result<HashMap<String, String>, String> {
        if !self.backup_path.exists() {
            return Ok(HashMap::new());
        }
        let txt = fs::read_to_string(&self.backup_path)
            .map_err(|e| format!("Could not read '{}': {e}", self.backup_path.display()))?;
        if txt.trim().is_empty() {
            return Ok(HashMap::new());
        }
        serde_json::from_str(&txt)
            .map_err(|e| format!("Corrupt backup file '{}': {e}", self.backup_path.display()))
    }

    fn save_backups(&self, backups: &HashMap<String, String>) -> Result<(), String> {
        if let Some(parent) = self.backup_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create backup dir '{}': {e}", parent.display()))?;
        }
        let tmp = self.backup_path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(backups).map_err(|e| e.to_string())?;
        fs::write(&tmp, data).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &self.backup_path).map_err(|e| e.to_string())
    }
}

impl Default for AdvancedTweaksClient {
    fn default() -> Self {
        Self::new()
    }
}

struct GamePriorityBackup {
    resp: Option<u32>,
    gpu: Option<u32>,
    prio: Option<u32>,
    cat: Option<String>,
}

pub struct RamOptimizer;

impl RamOptimizer {
    const SKIP: [&'static str; 16] = [
        "idle", "system", "csrss", "lsass", "services", "smss", "wininit", "winlogon",
        "dwm", "audiodg", "svchost", "msmpeng", "nissrv", "securityhealthservice", "gametune",
        "memory compression",
    ];

    pub fn read_memory_status(&self) -> MemoryStatusSnapshot {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            dwMemoryLoad: 0,
            ullTotalPhys: 0,
            ullAvailPhys: 0,
            ullTotalPageFile: 0,
            ullAvailPageFile: 0,
            ullTotalVirtual: 0,
            ullAvailVirtual: 0,
            ullAvailExtendedVirtual: 0,
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut mem) };
        if ok == 0 || mem.ullTotalPhys == 0 {
            return MemoryStatusSnapshot {
                total_bytes: 0,
                available_bytes: 0,
                used_percent: 0.0,
            };
        }
        let total = mem.ullTotalPhys;
        let avail = mem.ullAvailPhys;
        let used = total.saturating_sub(avail);
        let pct = ((used as f64 / total as f64) * 100.0 * 10.0).round() / 10.0;
        MemoryStatusSnapshot {
            total_bytes: total,
            available_bytes: avail,
            used_percent: pct,
        }
    }

    pub fn trim_working_sets(&self) -> RamTrimResult {
        let before = self.read_memory_status();
        let current_pid = unsafe { GetCurrentProcessId() };
        let mut current_session = 0u32;
        unsafe { ProcessIdToSessionId(current_pid, &mut current_session) };
        let mut trimmed = 0usize;
        let mut skipped_or_denied = 0usize;

        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if !snap.is_null() && snap != (-1isize as HANDLE) {
                let mut pe = PROCESSENTRY32W {
                    dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                    cntUsage: 0,
                    th32ProcessID: 0,
                    th32DefaultHeapID: 0,
                    th32ModuleID: 0,
                    cntThreads: 0,
                    th32ParentProcessID: 0,
                    pcPriClassBase: 0,
                    dwFlags: 0,
                    szExeFile: [0; 260],
                };
                if Process32FirstW(snap, &mut pe) != 0 {
                    loop {
                        let pid = pe.th32ProcessID;
                        if pid != 0 && pid != current_pid {
                            let mut sess = 0u32;
                            if ProcessIdToSessionId(pid, &mut sess) != 0
                                && sess == current_session
                            {
                                let end = pe
                                    .szExeFile
                                    .iter()
                                    .position(|&c| c == 0)
                                    .unwrap_or(pe.szExeFile.len());
                                let exe = String::from_utf16_lossy(&pe.szExeFile[..end]);
                                let stem = Path::new(&exe)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("");
                                if Self::SKIP.iter().any(|s| s.eq_ignore_ascii_case(stem)) {
                                    skipped_or_denied += 1;
                                } else {
                                    let h = OpenProcess(
                                        PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA,
                                        0,
                                        pid,
                                    );
                                    if h.is_null() {
                                        skipped_or_denied += 1;
                                    } else {
                                        if K32EmptyWorkingSet(h) != 0 {
                                            trimmed += 1;
                                        } else {
                                            skipped_or_denied += 1;
                                        }
                                        CloseHandle(h);
                                    }
                                }
                            }
                        }
                        if Process32NextW(snap, &mut pe) == 0 {
                            break;
                        }
                    }
                }
                CloseHandle(snap);
            }
        }

        let after = self.read_memory_status();
        let freed = after.available_bytes.saturating_sub(before.available_bytes);
        let summary = if freed > 0 {
            format!(
                "Trimmed {trimmed} processes ({skipped_or_denied} protected/denied) and freed {} physical RAM ({} available).",
                format_bytes(freed),
                format_bytes(after.available_bytes)
            )
        } else {
            format!(
                "Trimmed {trimmed} processes ({skipped_or_denied} protected/denied); {} available.",
                format_bytes(after.available_bytes)
            )
        };
        RamTrimResult {
            processes_trimmed: trimmed,
            skipped_or_denied,
            freed_bytes: freed,
            before,
            after,
            summary,
        }
    }
}

pub struct DebloatClient;

impl DebloatClient {
    pub fn scan_bloat_apps(&self) -> Result<Vec<BloatAppCandidate>, String> {
        let out = Self::run_ps(
            "Get-AppxPackage | Select-Object Name, PackageFullName | ConvertTo-Json -Compress",
        )?;
        let trimmed = out.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let val = serde_json::from_str::<serde_json::Value>(trimmed)
            .map_err(|e| format!("Failed to parse Get-AppxPackage JSON: {e}"))?;
        let mut results = Vec::new();
        match val {
            serde_json::Value::Array(arr) => {
                for el in arr {
                    Self::try_push(&el, &mut results);
                }
            }
            serde_json::Value::Object(_) => Self::try_push(&val, &mut results),
            _ => return Err("Unexpected JSON type from Get-AppxPackage.".into()),
        }
        results.sort_by(|a, b| {
            a.display_name
                .to_lowercase()
                .cmp(&b.display_name.to_lowercase())
        });
        Ok(results)
    }

    pub fn remove_package(&self, candidate: &BloatAppCandidate) -> Result<(), String> {
        if BloatwareCatalog::is_protected(&candidate.package_name)
            || BloatwareCatalog::match_safe_candidate(&candidate.package_name, &candidate.full_name)
                .is_none()
        {
            return Err("GameTune refused to remove a protected or unrecognized package.".into());
        }
        let valid_chars = candidate
            .full_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-' | '~'));
        if !valid_chars || candidate.full_name.is_empty() {
            return Err("Package identifier contains unexpected characters.".into());
        }
        let script = format!(
            "Remove-AppxPackage -Package '{}' -ErrorAction Stop",
            candidate.full_name
        );
        Self::run_ps(&script).map(|_| ())
    }

    fn try_push(el: &serde_json::Value, results: &mut Vec<BloatAppCandidate>) {
        let Some(name) = el["Name"].as_str() else {
            return;
        };
        let Some(full) = el["PackageFullName"].as_str() else {
            return;
        };
        if let Some(m) = BloatwareCatalog::match_safe_candidate(name, full) {
            results.push(m);
        }
    }

    fn run_ps(script: &str) -> Result<String, String> {
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Could not start powershell.exe: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "Appx operation failed.".into()
            } else {
                err
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_legacy_pascal_case_tweak_backups() {
        let json = r#"{
          "game_mode": {
            "game_mode": {
              "SubKey": "Software\\Microsoft\\GameBar",
              "ValueName": "AutoGameModeEnabled",
              "Existed": true,
              "DwordValue": 1,
              "StringValue": null
            }
          },
          "adv_test": {
            "neg": {
              "SubKey": "Software\\Test",
              "ValueName": "Index",
              "Existed": true,
              "DwordValue": -1,
              "StringValue": null
            }
          }
        }"#;
        let map: HashMap<String, HashMap<String, RegistryBackupValue>> =
            serde_json::from_str(json).unwrap();
        let gm = &map["game_mode"]["game_mode"];
        assert_eq!(gm.sub_key, r"Software\Microsoft\GameBar");
        assert_eq!(gm.value_name, "AutoGameModeEnabled");
        assert!(gm.existed);
        assert_eq!(gm.dword_value, Some(1));
        assert_eq!(gm.string_value, None);
        assert_eq!(map["adv_test"]["neg"].dword_value, Some(u32::MAX));
    }
}
