use crate::domain::{
    decode_registry_string_bytes, format_bytes, AppClassifier, AppKind, BackgroundApp,
    DnsBenchmarkEntry, DriveHealth, GameModeState, GamingConfigParser, GpuPreferenceEntry,
    HardwareSnapshot, InstalledApp, NetworkSnapshot, ReadinessItem, StartupEntry,
};
use crate::infra::{to_wide, CREATE_NO_WINDOW};
use chrono::Local;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};

#[link(name = "kernel32")]
extern "system" {
    fn ProcessIdToSessionId(dwProcessId: u32, pSessionId: *mut u32) -> BOOL;
}
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    SW_SHOWNORMAL,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_BINARY, REG_DWORD, REG_QWORD};
use winreg::RegKey;

const DRIVE_FIXED: u32 = 3;

pub struct HardwareProbe;

impl HardwareProbe {
    pub fn read(&self) -> HardwareSnapshot {
        let (gpu, gpu_driver) = Self::read_gpu();
        let (ram, ram_used_percent) = Self::read_ram();
        let (storage, has_low_disk_space, drives) = Self::read_storage();
        let (has_battery, is_plugged_in) = Self::read_power_status();
        HardwareSnapshot {
            cpu: Self::read_cpu(),
            gpu,
            gpu_driver,
            ram,
            ram_used_percent,
            windows_version: Self::read_windows(),
            storage,
            drives,
            has_low_disk_space,
            has_battery,
            is_plugged_in,
            scanned_at: Local::now().format("%I:%M %p").to_string(),
        }
    }

    pub fn try_has_battery(&self) -> Option<bool> {
        Self::read_power_status().0
    }

    fn read_power_status() -> (Option<bool>, Option<bool>) {
        let mut sps = SYSTEM_POWER_STATUS {
            ACLineStatus: 255,
            BatteryFlag: 255,
            BatteryLifePercent: 255,
            SystemStatusFlag: 0,
            BatteryLifeTime: u32::MAX,
            BatteryFullLifeTime: u32::MAX,
        };
        let ok = unsafe { GetSystemPowerStatus(&mut sps) };
        if ok == 0 {
            return (None, None);
        }
        let has_battery = if sps.BatteryFlag == 255 {
            None
        } else if (sps.BatteryFlag & 128) != 0 {
            Some(false)
        } else {
            Some(true)
        };
        let plugged = match sps.ACLineStatus {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        };
        (has_battery, plugged)
    }

    fn read_cpu() -> String {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let Ok(cp) = hklm.open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor") else {
            return "Could not read CPU.".into();
        };
        let logical_count = cp.enum_keys().flatten().count();
        let Ok(cpu0) = cp.open_subkey("0") else {
            return "Could not read CPU.".into();
        };
        let name: String = cpu0
            .get_value::<String, _>("ProcessorNameString")
            .unwrap_or_else(|_| "Unknown CPU".into())
            .trim()
            .to_string();
        if logical_count > 0 {
            format!("{name} ({logical_count} logical threads)")
        } else {
            name
        }
    }

    fn read_gpu() -> (String, String) {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let Ok(class_key) = hklm.open_subkey(
            r"SYSTEM\ControlSet001\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
        ) else {
            return ("Could not read display adapter.".into(), String::new());
        };
        let mut entries: Vec<(String, String, u64)> = Vec::new();
        for sub in class_key.enum_keys().flatten() {
            if sub.parse::<u32>().is_err() {
                continue;
            }
            let Ok(adapter) = class_key.open_subkey(&sub) else {
                continue;
            };
            let desc: String = adapter
                .get_value::<String, _>("DriverDesc")
                .unwrap_or_default()
                .trim()
                .to_string();
            if desc.is_empty() {
                continue;
            }
            let drv: String = adapter
                .get_value::<String, _>("DriverVersion")
                .unwrap_or_default()
                .trim()
                .to_string();
            let vram = Self::read_qword_or_bytes(&adapter, "HardwareInformation.qwMemorySize")
                .unwrap_or(0);
            entries.push((desc, drv, vram));
        }
        if entries.is_empty() {
            return ("Could not read display adapter.".into(), String::new());
        }
        let specific: Vec<_> = entries
            .iter()
            .filter(|(n, _, _)| !n.to_lowercase().contains("microsoft basic display"))
            .cloned()
            .collect();
        let shown = if specific.is_empty() { entries } else { specific };
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for (n, _, _) in &shown {
            if seen.insert(n.to_lowercase()) {
                names.push(n.clone());
            }
        }
        let max_vram = shown.iter().map(|(_, _, v)| *v).max().unwrap_or(0);
        let mut gpu_text = names.join(", ");
        if max_vram > 0 {
            gpu_text.push_str(&format!(" ({} VRAM)", format_bytes(max_vram)));
        }
        let driver = shown
            .into_iter()
            .map(|(_, d, _)| d)
            .find(|d| !d.is_empty())
            .unwrap_or_default();
        (gpu_text, driver)
    }

    fn read_qword_or_bytes(key: &RegKey, name: &str) -> Option<u64> {
        let val = key.get_raw_value(name).ok()?;
        match val.vtype {
            REG_QWORD if val.bytes.len() >= 8 => {
                Some(u64::from_le_bytes(val.bytes[..8].try_into().ok()?))
            }
            REG_BINARY if val.bytes.len() >= 8 => {
                Some(u64::from_le_bytes(val.bytes[..8].try_into().ok()?))
            }
            REG_DWORD if val.bytes.len() >= 4 => {
                Some(u32::from_le_bytes(val.bytes[..4].try_into().ok()?) as u64)
            }
            _ => None,
        }
    }

    fn read_ram() -> (String, Option<f64>) {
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
            return ("Could not read installed memory.".into(), None);
        }
        let total = mem.ullTotalPhys;
        let avail = mem.ullAvailPhys;
        let used = total.saturating_sub(avail);
        let pct = ((used as f64 / total as f64) * 100.0 * 10.0).round() / 10.0;
        let text = format!(
            "{} installed ({} free · {:.0}% used)",
            format_bytes(total),
            format_bytes(avail),
            pct
        );
        (text, Some(pct))
    }

    fn read_windows() -> String {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let Ok(nt) = hklm.open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
            return "Windows".into();
        };
        let mut product: String = nt
            .get_value::<String, _>("ProductName")
            .unwrap_or_else(|_| "Windows".into());
        let build_str: String = nt
            .get_value::<String, _>("CurrentBuildNumber")
            .unwrap_or_default();
        let display_ver: String = nt
            .get_value::<String, _>("DisplayVersion")
            .unwrap_or_default();
        if let Ok(build_num) = build_str.parse::<u32>() {
            if build_num >= 22000 && product.contains("Windows 10") {
                product = product.replace("Windows 10", "Windows 11");
            }
        }
        if !display_ver.is_empty() && !build_str.is_empty() {
            format!("{product} {display_ver} (build {build_str})")
        } else if !build_str.is_empty() {
            format!("{product} (build {build_str})")
        } else {
            product
        }
    }

    fn read_storage() -> (String, Option<bool>, Vec<DriveHealth>) {
        let mask = unsafe { GetLogicalDrives() };
        if mask == 0 {
            return ("No fixed disks were ready to read.".into(), None, Vec::new());
        }
        let mut parts = Vec::new();
        let mut drives = Vec::new();
        let mut low_space = false;
        for idx in 0..26u32 {
            if (mask & (1 << idx)) == 0 {
                continue;
            }
            let letter = (b'A' + idx as u8) as char;
            let root = format!("{letter}:\\");
            let wide = to_wide(&root);
            let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
            if kind != DRIVE_FIXED {
                continue;
            }
            let mut free_avail = 0u64;
            let mut total = 0u64;
            let mut total_free = 0u64;
            let ok = unsafe {
                GetDiskFreeSpaceExW(
                    wide.as_ptr(),
                    &mut free_avail,
                    &mut total,
                    &mut total_free,
                )
            };
            if ok == 0 || total == 0 {
                continue;
            }
            let pct_free = ((free_avail as f64 / total as f64) * 100.0).round();
            let pct_used = (((total.saturating_sub(free_avail)) as f64 / total as f64) * 100.0).round();
            let is_low = pct_free < 15.0;
            if is_low {
                low_space = true;
            }
            let name = format!("{letter}:");
            let tag = if is_low { " [LOW]" } else { "" };
            parts.push(format!(
                "{name}  {} free of {} ({pct_free:.0}% free){tag}",
                format_bytes(free_avail),
                format_bytes(total)
            ));
            drives.push(DriveHealth {
                name,
                free_bytes: free_avail,
                total_bytes: total,
                used_percent: pct_used,
                is_low_space: is_low,
            });
        }
        if parts.is_empty() {
            ("No fixed disks were ready to read.".into(), None, Vec::new())
        } else {
            (parts.join("\n"), Some(low_space), drives)
        }
    }
}

pub struct GameModeProbe;

impl GameModeProbe {
    pub fn read(&self) -> GameModeState {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let Ok(key) = hkcu.open_subkey(r"Software\Microsoft\GameBar") else {
            return GameModeState {
                status: "Unverified".into(),
                detail: "Windows has no Game Bar setting for this account yet. Enable Game Mode or check Settings.".into(),
            };
        };
        match key.get_value::<u32, _>("AutoGameModeEnabled") {
            Ok(1) => GameModeState {
                status: "On".into(),
                detail: "Windows Game Mode is On.".into(),
            },
            Ok(_) => GameModeState {
                status: "Off".into(),
                detail: "Windows Game Mode is Off.".into(),
            },
            Err(_) => GameModeState {
                status: "Unverified".into(),
                detail: "Game Mode value is unset; Windows uses its default behavior.".into(),
            },
        }
    }
}

pub struct BackgroundAppProbe;

impl BackgroundAppProbe {
    const IGNORE: [&'static str; 18] = [
        "explorer", "shellexperiencehost", "searchhost", "startmenuexperiencehost",
        "applicationframehost", "systemsettings", "textinputhost", "gamebar",
        "gamingservices", "gamingservicesnet", "securityhealthsystray", "gametune",
        "dwm", "sihost", "ctfmon", "runtimebroker", "lockapp", "taskmgr",
    ];

    pub fn read(&self) -> Vec<BackgroundApp> {
        struct Ctx {
            current_session: u32,
            current_pid: u32,
            seen_pids: HashSet<u32>,
            items: Vec<BackgroundApp>,
        }
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam as *mut Ctx);
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 || pid == ctx.current_pid || !ctx.seen_pids.insert(pid) {
                return 1;
            }
            let mut sess = 0u32;
            if ProcessIdToSessionId(pid, &mut sess) == 0 || sess != ctx.current_session {
                return 1;
            }
            let mut title_buf = vec![0u16; (len as usize) + 1];
            let copied = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
            if copied <= 0 {
                return 1;
            }
            let title = String::from_utf16_lossy(&title_buf[..copied as usize]).trim().to_string();
            if title.is_empty() {
                return 1;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
            if handle.is_null() {
                return 1;
            }
            let mut name_buf = [0u16; 512];
            let mut name_len = name_buf.len() as u32;
            let got_name = QueryFullProcessImageNameW(handle, 0, name_buf.as_mut_ptr(), &mut name_len);
            let mut pmc = PROCESS_MEMORY_COUNTERS {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                PageFaultCount: 0,
                PeakWorkingSetSize: 0,
                WorkingSetSize: 0,
                QuotaPeakPagedPoolUsage: 0,
                QuotaPagedPoolUsage: 0,
                QuotaPeakNonPagedPoolUsage: 0,
                QuotaNonPagedPoolUsage: 0,
                PagefileUsage: 0,
                PeakPagefileUsage: 0,
            };
            let got_mem = K32GetProcessMemoryInfo(handle, &mut pmc, pmc.cb);
            CloseHandle(handle);

            if got_name == 0 || got_mem == 0 {
                return 1;
            }
            let exe_path = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let proc_name = Path::new(&exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if proc_name.is_empty()
                || BackgroundAppProbe::IGNORE
                    .iter()
                    .any(|ig| ig.eq_ignore_ascii_case(&proc_name))
            {
                return 1;
            }
            let mb = ((pmc.WorkingSetSize as f64 / 1024.0 / 1024.0) * 10.0).round() / 10.0;
            ctx.items.push(BackgroundApp {
                process_name: proc_name,
                window_title: title,
                memory_mb: mb,
                process_id: pid,
                hwnd: hwnd as isize,
            });
            1
        }

        let current_pid = unsafe { GetCurrentProcessId() };
        let mut current_session = 0u32;
        unsafe { ProcessIdToSessionId(current_pid, &mut current_session) };
        let mut ctx = Ctx {
            current_session,
            current_pid,
            seen_pids: HashSet::new(),
            items: Vec::new(),
        };
        unsafe {
            EnumWindows(Some(enum_proc), &mut ctx as *mut Ctx as LPARAM);
        }
        ctx.items
            .sort_by(|a, b| b.memory_mb.total_cmp(&a.memory_mb));
        ctx.items.truncate(25);
        ctx.items
    }
}

pub struct StartupProbe;

impl StartupProbe {
    const RUN_SUBKEY: &'static str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED_SUBKEY: &'static str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    pub fn read(&self) -> Vec<StartupEntry> {
        self.read_checked().0
    }

    pub fn read_checked(&self) -> (Vec<StartupEntry>, Vec<String>) {
        let mut list = Vec::new();
        let mut errors = Vec::new();
        let approved = Self::read_approved_states(&mut errors);
        Self::read_run_key(
            HKEY_CURRENT_USER,
            Self::RUN_SUBKEY,
            "HKCU\\...\\Run",
            &mut list,
            Some(&approved),
            true,
            &mut errors,
        );
        Self::read_run_key(
            HKEY_LOCAL_MACHINE,
            Self::RUN_SUBKEY,
            "HKLM\\...\\Run",
            &mut list,
            None,
            false,
            &mut errors,
        );
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let folder = Path::new(&appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup");
            if folder.exists() {
                match fs::read_dir(&folder) {
                    Ok(entries) => {
                        for item in entries {
                            match item {
                                Ok(de) => {
                                    let p = de.path();
                                    if p.is_file() {
                                        let name = p
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("")
                                            .to_string();
                                        if !name.eq_ignore_ascii_case("desktop.ini") {
                                            list.push(StartupEntry {
                                                name,
                                                command: p.to_string_lossy().into_owned(),
                                                source: "Startup folder".into(),
                                                is_enabled: true,
                                                can_toggle: false,
                                                kind: AppKind::Optional,
                                            });
                                        }
                                    }
                                }
                                Err(e) => errors.push(format!("Startup folder entry unreadable: {e}")),
                            }
                        }
                    }
                    Err(e) => errors.push(format!("Could not read Startup folder '{}': {e}", folder.display())),
                }
            }
        }
        (list, errors)
    }

    pub fn set_user_startup_enabled(&self, entry_name: &str, enable: bool) -> Result<(), String> {
        if entry_name.trim().is_empty() {
            return Err("Startup entry name is invalid.".into());
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let run = hkcu
            .open_subkey(Self::RUN_SUBKEY)
            .map_err(|e| format!("Could not read startup Run key: {e}"))?;
        let command: String = run
            .get_value(entry_name)
            .map_err(|e| format!("Startup entry '{entry_name}' not found under HKCU\\...\\Run: {e}"))?;
        if AppClassifier::classify(entry_name, &command) == AppKind::Security {
            return Err("GameTune will not disable security startup entries.".into());
        }
        let (approved, _) = hkcu
            .create_subkey(Self::APPROVED_SUBKEY)
            .map_err(|e| format!("Could not open StartupApproved key: {e}"))?;
        let mut data = [0u8; 12];
        data[0] = if enable { 0x02 } else { 0x03 };
        let val = winreg::RegValue {
            bytes: data.to_vec(),
            vtype: REG_BINARY,
        };
        approved
            .set_raw_value(entry_name, &val)
            .map_err(|e| format!("Failed to update startup entry: {e}"))?;
        let verify = approved
            .get_raw_value(entry_name)
            .map_err(|e| format!("Post-write readback of StartupApproved failed: {e}"))?;
        let actual_enabled = !verify.bytes.is_empty() && (verify.bytes[0] & 0x01) == 0;
        if actual_enabled != enable {
            return Err(format!(
                "Verification failed for startup entry '{entry_name}': expected enabled={enable}, read back {actual_enabled}."
            ));
        }
        Ok(())
    }

    fn read_approved_states(errors: &mut Vec<String>) -> HashMap<String, bool> {
        let mut map = HashMap::new();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        match hkcu.open_subkey(Self::APPROVED_SUBKEY) {
            Ok(key) => {
                for res in key.enum_values() {
                    match res {
                        Ok((name, val)) if !val.bytes.is_empty() => {
                            map.insert(name.to_lowercase(), (val.bytes[0] & 0x01) == 0);
                        }
                        Ok(_) => {}
                        Err(e) => errors.push(format!("StartupApproved read error: {e}")),
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => errors.push(format!("Could not open HKCU StartupApproved\\Run: {e}")),
        }
        map
    }

    fn read_run_key(
        hive: winreg::HKEY,
        subkey: &str,
        source: &str,
        list: &mut Vec<StartupEntry>,
        approved: Option<&HashMap<String, bool>>,
        can_toggle_user: bool,
        errors: &mut Vec<String>,
    ) {
        let root = RegKey::predef(hive);
        let key = match root.open_subkey(subkey) {
            Ok(k) => k,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                errors.push(format!("Could not open {source}: {e}"));
                return;
            }
        };
        for res in key.enum_values() {
            let (name, val) = match res {
                Ok(pair) => pair,
                Err(e) => {
                    errors.push(format!("Value enumeration error in {source}: {e}"));
                    continue;
                }
            };
            if name.trim().is_empty() {
                continue;
            }
            let Some(command) = decode_registry_string_bytes(val.vtype as u32, &val.bytes) else {
                continue;
            };
            let kind = AppClassifier::classify(&name, &command);
            let enabled = approved
                .and_then(|m| m.get(&name.to_lowercase()).copied())
                .unwrap_or(true);
            let can_toggle = can_toggle_user && kind != AppKind::Security;
            list.push(StartupEntry {
                name,
                command,
                source: source.into(),
                is_enabled: enabled,
                can_toggle,
                kind,
            });
        }
    }
}

pub struct InstalledAppProbe;

impl InstalledAppProbe {
    pub fn read(&self) -> Vec<InstalledApp> {
        let mut found: BTreeMap<String, InstalledApp> = BTreeMap::new();
        Self::read_hive(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            &mut found,
        );
        Self::read_hive(
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            &mut found,
        );
        Self::read_hive(
            HKEY_LOCAL_MACHINE,
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            &mut found,
        );
        let mut list: Vec<_> = found.into_values().collect();
        list.sort_by(|a, b| {
            let a_opt = if a.kind == AppKind::Optional { 0 } else { 1 };
            let b_opt = if b.kind == AppKind::Optional { 0 } else { 1 };
            a_opt
                .cmp(&b_opt)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        list
    }

    fn read_hive(hive: winreg::HKEY, path: &str, found: &mut BTreeMap<String, InstalledApp>) {
        let root = RegKey::predef(hive);
        let Ok(uninstall) = root.open_subkey(path) else {
            return;
        };
        for sub in uninstall.enum_keys().flatten() {
            let Ok(k) = uninstall.open_subkey(&sub) else {
                continue;
            };
            if k.get_value::<u32, _>("SystemComponent").ok() == Some(1) {
                continue;
            }
            if k.get_value::<String, _>("ParentKeyName")
                .is_ok_and(|s| !s.trim().is_empty())
            {
                continue;
            }
            if let Ok(rel) = k.get_value::<String, _>("ReleaseType") {
                if matches!(rel.as_str(), "Update" | "Hotfix" | "Security Update") {
                    continue;
                }
            }
            let Ok(name) = k.get_value::<String, _>("DisplayName") else {
                continue;
            };
            let name = name.trim().to_string();
            if name.is_empty() {
                continue;
            }
            let publisher = k
                .get_value::<String, _>("Publisher")
                .unwrap_or_else(|_| "Unknown publisher".into())
                .trim()
                .to_string();
            let version = k
                .get_value::<String, _>("DisplayVersion")
                .unwrap_or_default()
                .trim()
                .to_string();
            let kind = AppClassifier::classify(&name, &publisher);
            let id = format!("{}|{}", name.to_lowercase(), publisher.to_lowercase());
            found.insert(
                id,
                InstalledApp {
                    name,
                    publisher,
                    version,
                    kind,
                    advice: AppClassifier::advice(kind).into(),
                },
            );
        }
    }
}

pub struct SettingsLinks;

impl SettingsLinks {
    pub const GAME_MODE: &'static str = "ms-settings:gaming-gamemode";
    pub const GRAPHICS: &'static str = "ms-settings:display-advancedgraphics";
    pub const STARTUP: &'static str = "ms-settings:startupapps";
    pub const APPS: &'static str = "ms-settings:appsfeatures";
    pub const DISPLAY: &'static str = "ms-settings:display";
    pub const MOUSE: &'static str = "ms-settings:mousetouchpad";
    pub const STORAGE: &'static str = "ms-settings:storagesense";
    pub const POWER: &'static str = "ms-settings:powersleep";

    const ALLOWED: [&'static str; 8] = [
        Self::GAME_MODE,
        Self::GRAPHICS,
        Self::STARTUP,
        Self::APPS,
        Self::DISPLAY,
        Self::MOUSE,
        Self::STORAGE,
        Self::POWER,
    ];

    pub fn open(uri: &str) -> Result<(), String> {
        if !Self::ALLOWED.iter().any(|u| u.eq_ignore_ascii_case(uri)) {
            return Err("That settings link is not one GameTune is allowed to open.".into());
        }
        let op = to_wide("open");
        let file = to_wide(uri);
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
            return Err("Windows refused to open that settings page.".into());
        }
        Ok(())
    }
}

pub struct GamingReadinessProbe;

impl GamingReadinessProbe {
    pub fn evaluate(
        &self,
        hardware: &HardwareSnapshot,
        game_mode: &GameModeState,
        network: &NetworkSnapshot,
    ) -> Vec<ReadinessItem> {
        vec![
            GamingConfigParser::evaluate_game_mode(&game_mode.status),
            Self::read_hags(),
            Self::read_windowed_optimizations(),
            GamingConfigParser::evaluate_memory_headroom(hardware.ram_used_percent),
            Self::evaluate_storage(hardware.has_low_disk_space),
            ReadinessItem {
                name: "Network Adapter".into(),
                status: if network.is_wired {
                    "Wired (Ethernet)".into()
                } else {
                    "Wireless / Other".into()
                },
                tone: if network.is_wired {
                    crate::domain::ReadinessTone::Ok
                } else {
                    crate::domain::ReadinessTone::Info
                },
                detail: network.detail.clone(),
            },
        ]
    }

    pub fn read_per_app_gpu_preferences(&self) -> Vec<GpuPreferenceEntry> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let layers = hkcu
            .open_subkey(r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers")
            .ok();
        let Ok(key) = hkcu.open_subkey(r"Software\Microsoft\DirectX\UserGpuPreferences") else {
            return Vec::new();
        };
        let mut list = Vec::new();
        for (name, _) in key.enum_values().flatten() {
            if name.trim().is_empty() || !name.to_lowercase().ends_with(".exe") {
                continue;
            }
            let Ok(raw) = key.get_value::<String, _>(&name) else {
                continue;
            };
            if !raw.to_lowercase().contains("gpupreference=") {
                continue;
            }
            let fso_disabled = layers
                .as_ref()
                .and_then(|l| l.get_value::<String, _>(&name).ok())
                .is_some_and(|v| v.to_uppercase().contains("DISABLEDXMAXIMIZEDWINDOWEDMODE"));
            let app_name = Path::new(&name)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&name)
                .to_string();
            list.push(GpuPreferenceEntry {
                app_name,
                executable_path: name,
                preference: GamingConfigParser::describe_gpu_preference(&raw).into(),
                fullscreen_opt_disabled: fso_disabled,
            });
        }
        list.sort_by_key(|a| a.app_name.to_lowercase());
        list
    }

    fn read_hags() -> ReadinessItem {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let mode = hklm
            .open_subkey(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers")
            .ok()
            .and_then(|k| k.get_value::<u32, _>("HwSchMode").ok());
        GamingConfigParser::evaluate_hags(mode)
    }

    fn read_windowed_optimizations() -> ReadinessItem {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let raw = hkcu
            .open_subkey(r"Software\Microsoft\DirectX\UserGpuPreferences")
            .ok()
            .and_then(|k| k.get_value::<String, _>("DirectXUserGlobalSettings").ok());
        GamingConfigParser::evaluate_windowed_optimizations(raw.as_deref())
    }

    fn evaluate_storage(has_low_space: Option<bool>) -> ReadinessItem {
        match has_low_space {
            Some(true) => ReadinessItem {
                name: "Drive Free Space".into(),
                status: "Low (<15% free)".into(),
                tone: crate::domain::ReadinessTone::Warn,
                detail: "One or more drives have under 15% free space. Full SSDs can stutter during asset streaming.".into(),
            },
            Some(false) => ReadinessItem {
                name: "Drive Free Space".into(),
                status: "Healthy".into(),
                tone: crate::domain::ReadinessTone::Ok,
                detail: "All fixed drives have at least 15% free space.".into(),
            },
            None => ReadinessItem {
                name: "Drive Free Space".into(),
                status: "Unknown".into(),
                tone: crate::domain::ReadinessTone::Info,
                detail: "Could not check free disk percentages.".into(),
            },
        }
    }
}

pub struct NetworkProbe;

impl NetworkProbe {
    pub fn read_adapter(&self) -> NetworkSnapshot {
        let out = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-NetAdapter | Where-Object Status -eq 'Up' | Sort-Object -Property @{Expression={$_.InterfaceDescription -match 'Ethernet|Realtek|Intel|Killer'}}, LinkSpeed -Descending | Select-Object -First 1 Name, InterfaceDescription, LinkSpeed, MediaType | ConvertTo-Json -Compress",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        match out {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                match serde_json::from_str::<serde_json::Value>(text.trim()) {
                    Ok(v) => {
                        let name = v["Name"].as_str().unwrap_or("Adapter");
                        let speed = v["LinkSpeed"].as_str().unwrap_or("Active");
                        let media = v["MediaType"].as_str().unwrap_or("");
                        let is_wired = media.eq_ignore_ascii_case("802.3")
                            || name.to_lowercase().contains("ethernet");
                        let kind = if is_wired { "Ethernet" } else { "Wi-Fi / Wireless" };
                        let summary = format!("{kind} · {speed} ({name})");
                        let detail = if is_wired {
                            format!("Connected over {name} at {speed}. Wired connections give the lowest ping jitter.")
                        } else {
                            format!("Connected over {name} ({speed}). If you notice ping spikes in online games, Ethernet is steadier than Wi-Fi.")
                        };
                        NetworkSnapshot {
                            summary,
                            detail,
                            is_wired,
                        }
                    }
                    Err(e) => NetworkSnapshot {
                        summary: "Network adapter parse error".into(),
                        detail: format!("Get-NetAdapter returned unparseable output: {e}"),
                        is_wired: false,
                    },
                }
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                NetworkSnapshot {
                    summary: "Network adapter query failed".into(),
                    detail: if stderr.is_empty() {
                        format!("Get-NetAdapter exited with code {:?}.", output.status.code())
                    } else {
                        stderr
                    },
                    is_wired: false,
                }
            }
            Err(e) => NetworkSnapshot {
                summary: "Network adapter query error".into(),
                detail: format!("Could not start powershell.exe for Get-NetAdapter: {e}"),
                is_wired: false,
            },
        }
    }

    pub fn benchmark_dns(&self) -> Vec<DnsBenchmarkEntry> {
        let targets = [
            ("Cloudflare", "1.1.1.1"),
            ("Google DNS", "8.8.8.8"),
            ("Quad9", "9.9.9.9"),
        ];
        let handles: Vec<_> = targets
            .into_iter()
            .map(|(name, ip)| {
                std::thread::spawn(move || {
                    let avg = Self::ping_target(ip);
                    let status = match avg {
                        Some(ms) => format!("{ms:.1} ms avg"),
                        None => "No reply / blocked".into(),
                    };
                    DnsBenchmarkEntry {
                        provider: name.into(),
                        ip: ip.into(),
                        avg_ms: avg,
                        status,
                    }
                })
            })
            .collect();

        let mut results: Vec<_> = handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect();
        results.sort_by(|a, b| {
            a.avg_ms
                .unwrap_or(f64::MAX)
                .total_cmp(&b.avg_ms.unwrap_or(f64::MAX))
        });
        results
    }

    fn ping_target(ip: &str) -> Option<f64> {
        let out = Command::new("ping.exe")
            .args(["-n", "3", "-w", "1200", ip])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut samples = Vec::new();
        for line in stdout.lines() {
            let low = line.to_lowercase();
            if low.contains("ttl=") {
                if let Some(idx) = low.find("time") {
                    let rest = &low[idx + 4..];
                    if let Some(ms_idx) = rest.find("ms") {
                        let num_part = rest[..ms_idx].trim_start_matches(['=', '<', ' ']);
                        if let Ok(val) = num_part.trim().parse::<f64>() {
                            samples.push(val);
                        }
                    }
                }
            }
        }
        if samples.is_empty() {
            None
        } else {
            let sum: f64 = samples.iter().sum();
            Some(((sum / samples.len() as f64) * 10.0).round() / 10.0)
        }
    }
}
