use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppKind {
    Optional,
    Security,
    DriverOrOem,
}

impl AppKind {
    pub fn label(self) -> &'static str {
        match self {
            AppKind::Optional => "Optional",
            AppKind::Security => "Security",
            AppKind::DriverOrOem => "DriverOrOem",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DriveHealth {
    pub name: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub used_percent: f64,
    pub is_low_space: bool,
}

#[derive(Debug, Clone)]
pub struct HardwareSnapshot {
    pub cpu: String,
    pub gpu: String,
    pub gpu_driver: String,
    pub ram: String,
    pub ram_used_percent: Option<f64>,
    pub windows_version: String,
    pub storage: String,
    pub drives: Vec<DriveHealth>,
    pub has_low_disk_space: Option<bool>,
    pub has_battery: Option<bool>,
    pub is_plugged_in: Option<bool>,
    pub scanned_at: String,
}

#[derive(Debug, Clone)]
pub struct GameModeState {
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct BackgroundApp {
    pub process_name: String,
    pub window_title: String,
    pub memory_mb: f64,
    pub process_id: u32,
    pub hwnd: isize,
}

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub kind: AppKind,
    pub advice: String,
}

#[derive(Debug, Clone)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    pub source: String,
    pub is_enabled: bool,
    pub can_toggle: bool,
    pub kind: AppKind,
}

#[derive(Debug, Clone)]
pub struct PowerPlanInfo {
    pub guid: String,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct PowerPlanRow {
    pub guid: String,
    pub name: String,
    pub is_active: bool,
    pub can_apply: bool,
    pub block_reason: String,
    pub benefit: String,
    pub downside: String,
}

#[derive(Debug, Clone)]
pub struct PowerOverview {
    pub has_battery: Option<bool>,
    pub active_name: String,
    pub active_guid: String,
    pub plans: Vec<PowerPlanRow>,
    pub can_restore: bool,
    pub restore_description: String,
}

#[derive(Debug, Clone)]
pub struct TempFileEntry {
    pub full_path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct TempPlan {
    pub root: String,
    pub files: Vec<String>,
    pub entries: Vec<TempFileEntry>,
    pub bytes: u64,
    pub skipped_recent: usize,
    pub skipped_protected: usize,
    pub skipped_unreadable: usize,
    pub hit_file_cap: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempDeleteResult {
    pub moved_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub bytes_reclaimed: u64,
    pub errors: Vec<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionRecord {
    #[serde(alias = "Id")]
    pub id: String,
    #[serde(alias = "Utc")]
    pub utc: String,
    #[serde(alias = "Category")]
    pub category: String,
    #[serde(alias = "Summary")]
    pub summary: String,
    #[serde(default, alias = "Target")]
    pub target: Option<String>,
    #[serde(default, alias = "BeforeState")]
    pub before_state: Option<String>,
    #[serde(default, alias = "AfterState")]
    pub after_state: Option<String>,
    #[serde(alias = "Result")]
    pub result: String,
    #[serde(default, alias = "RollbackAvailable")]
    pub rollback_available: bool,
    #[serde(default, alias = "Detail")]
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserSettings {
    #[serde(default, alias = "LightMode")]
    pub light_mode: bool,
}

#[derive(Debug, Clone)]
pub struct GpuPreferenceEntry {
    pub app_name: String,
    pub executable_path: String,
    pub preference: String,
    pub fullscreen_opt_disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessTone {
    Ok,
    Warn,
    Info,
}

#[derive(Debug, Clone)]
pub struct ReadinessItem {
    pub name: String,
    pub status: String,
    pub tone: ReadinessTone,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct NetworkSnapshot {
    pub summary: String,
    pub detail: String,
    pub is_wired: bool,
}

#[derive(Debug, Clone)]
pub struct DnsBenchmarkEntry {
    pub provider: String,
    pub ip: String,
    pub avg_ms: Option<f64>,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct TweakState {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub target_path: &'static str,
    pub description: &'static str,
    pub benefit: &'static str,
    pub downside: &'static str,
    pub is_optimized: bool,
    pub current_label: String,
    pub can_revert: bool,
    pub is_advanced: bool,
    pub requires_admin: bool,
    pub is_available: bool,
    pub is_balanced_safe: bool,
    pub error_note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MemoryStatusSnapshot {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_percent: f64,
}

impl MemoryStatusSnapshot {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.available_bytes)
    }
}

#[derive(Debug, Clone)]
pub struct RamTrimResult {
    pub processes_trimmed: usize,
    pub skipped_or_denied: usize,
    pub freed_bytes: u64,
    pub before: MemoryStatusSnapshot,
    pub after: MemoryStatusSnapshot,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct BloatAppCandidate {
    pub package_name: String,
    pub display_name: String,
    pub category: String,
    pub reason: String,
    pub full_name: String,
}

#[derive(Debug, Clone)]
pub struct AutoOptimizeSummary {
    pub tweaks_applied: usize,
    pub ram_freed_bytes: u64,
    pub dns_flushed: bool,
    pub power_note: String,
    pub warnings: Vec<String>,
    pub detail: String,
}

pub const ABSENT_SENTINEL: &str = "__ABSENT__";

pub fn format_shfileop_code(code: i32) -> &'static str {
    match code {
        0 => "Success",
        2 => "File not found (ERROR_FILE_NOT_FOUND)",
        3 => "Path not found (ERROR_PATH_NOT_FOUND)",
        5 => "Access denied (ERROR_ACCESS_DENIED)",
        32 => "File is locked / in use by another process (ERROR_SHARING_VIOLATION)",
        33 => "Region lock conflict (ERROR_LOCK_VIOLATION)",
        145 => "Directory is not empty (ERROR_DIR_NOT_EMPTY)",
        1223 => "Operation canceled (ERROR_CANCELLED)",
        0x71 => "Source and destination are the same (DE_SAMEFILE)",
        0x74 => "Destination is a subtree of source (DE_DESTSUBTREE)",
        0x75 => "Operation canceled (DE_OPCANCELLED)",
        0x78 => "Access denied on source file (DE_ACCESSDENIEDSRC)",
        0x79 => "Path exceeds MAX_PATH (DE_PATHTOODEEP)",
        0x7A => "Multiple destinations specified (DE_MANYDEST)",
        0x7C => "Invalid file path (DE_INVALIDFILES)",
        0x7E => "Mixed destination types (DE_DESTSAMETREE)",
        0x80 => "File exists / collision (DE_FLDDESTISFILE)",
        _ => "Windows shell error",
    }
}

pub struct TempCleanupAggregator;

impl TempCleanupAggregator {
    pub fn summarize(
        moved_count: usize,
        skipped_count: usize,
        failed_count: usize,
        bytes_reclaimed: u64,
        errors: Vec<String>,
    ) -> TempDeleteResult {
        let mut detail = format!(
            "Moved {moved_count} file(s) to Recycle Bin ({} reclaimed); {skipped_count} skipped, {failed_count} failed.",
            format_bytes(bytes_reclaimed)
        );
        if !errors.is_empty() {
            detail.push_str(&format!(" {} error(s) logged.", errors.len()));
        }
        TempDeleteResult {
            moved_count,
            skipped_count,
            failed_count,
            bytes_reclaimed,
            errors,
            detail,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TempCandidateStatus {
    Ready(u64),
    Recent,
    Protected,
    Unreadable,
}

pub fn classify_temp_file(
    is_dir: bool,
    is_reparse: bool,
    modified: Option<std::time::SystemTime>,
    cutoff: std::time::SystemTime,
    len: u64,
) -> TempCandidateStatus {
    if is_dir || is_reparse {
        return TempCandidateStatus::Protected;
    }
    let Some(mod_time) = modified else {
        return TempCandidateStatus::Unreadable;
    };
    if mod_time > cutoff {
        return TempCandidateStatus::Recent;
    }
    TempCandidateStatus::Ready(len)
}

pub fn decode_registry_string_bytes(vtype: u32, bytes: &[u8]) -> Option<String> {
    const REG_SZ_VAL: u32 = 1;
    const REG_EXPAND_SZ_VAL: u32 = 2;
    if vtype != REG_SZ_VAL && vtype != REG_EXPAND_SZ_VAL {
        return None;
    }
    if bytes.is_empty() {
        return Some(String::new());
    }
    if bytes.len() >= 2 && bytes.len().is_multiple_of(2) {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let text = String::from_utf16_lossy(&units)
            .trim_end_matches('\0')
            .to_string();
        return Some(text);
    }
    Some(
        String::from_utf8_lossy(bytes)
            .trim_end_matches('\0')
            .to_string(),
    )
}

pub fn verify_advanced_state_matches(
    kind: AdvancedTweakKind,
    mode_is_apply: bool,
    observed_primary: Option<u32>,
    observed_secondary: Option<u32>,
    expected_revert: Option<u32>,
) -> Result<(), String> {
    match kind {
        AdvancedTweakKind::ServiceDisable => {
            if mode_is_apply {
                if observed_primary == Some(4) {
                    Ok(())
                } else {
                    Err(format!(
                        "Expected service Start=4 (Disabled), found {:?}.",
                        observed_primary
                    ))
                }
            } else {
                let want = expected_revert.unwrap_or(3);
                if observed_primary == Some(want) {
                    Ok(())
                } else {
                    Err(format!(
                        "Expected restored service Start={want}, found {:?}.",
                        observed_primary
                    ))
                }
            }
        }
        AdvancedTweakKind::NetworkThrottling => {
            if mode_is_apply {
                if observed_primary == Some(0xFFFF_FFFF) {
                    Ok(())
                } else {
                    Err(format!(
                        "Expected NetworkThrottlingIndex=0xFFFFFFFF, found {:?}.",
                        observed_primary
                    ))
                }
            } else if observed_primary == expected_revert {
                Ok(())
            } else {
                Err(format!(
                    "Expected restored NetworkThrottlingIndex={:?}, found {:?}.",
                    expected_revert, observed_primary
                ))
            }
        }
        AdvancedTweakKind::GamePriority => {
            if mode_is_apply {
                if observed_primary.is_some_and(|v| v <= 10)
                    && observed_secondary.is_some_and(|p| p >= 6)
                {
                    Ok(())
                } else {
                    Err(format!(
                        "Expected SystemResponsiveness<=10 and Tasks\\Games\\Priority>=6, found ({:?}, {:?}).",
                        observed_primary, observed_secondary
                    ))
                }
            } else if observed_primary == expected_revert {
                Ok(())
            } else {
                Err(format!(
                    "Expected restored SystemResponsiveness={:?}, found {:?}.",
                    expected_revert, observed_primary
                ))
            }
        }
        AdvancedTweakKind::HibernateOff => {
            let want = if mode_is_apply { Some(0) } else { expected_revert.or(Some(1)) };
            if observed_primary == want || (!mode_is_apply && observed_primary != Some(0)) {
                Ok(())
            } else {
                Err(format!(
                    "Expected HibernateEnabled={:?}, found {:?}.",
                    want, observed_primary
                ))
            }
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub struct BuiltInPowerPlans;

impl BuiltInPowerPlans {
    pub const BALANCED: &'static str = "381b4222-f694-41f0-9685-ff5bb260df2e";
    pub const HIGH_PERFORMANCE: &'static str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
    pub const POWER_SAVER: &'static str = "a1841308-3541-4fab-bc81-f71556f20b4a";
    pub const ULTIMATE_PERFORMANCE: &'static str = "e9a42b02-d5df-448d-aa00-03f14749eb61";

    pub fn is_built_in(guid: &str) -> bool {
        guid.eq_ignore_ascii_case(Self::BALANCED)
            || guid.eq_ignore_ascii_case(Self::HIGH_PERFORMANCE)
            || guid.eq_ignore_ascii_case(Self::POWER_SAVER)
            || guid.eq_ignore_ascii_case(Self::ULTIMATE_PERFORMANCE)
    }

    pub fn is_aggressive(guid: &str) -> bool {
        guid.eq_ignore_ascii_case(Self::HIGH_PERFORMANCE)
            || guid.eq_ignore_ascii_case(Self::ULTIMATE_PERFORMANCE)
    }

    pub fn benefit(guid: &str) -> &'static str {
        if guid.eq_ignore_ascii_case(Self::BALANCED) {
            "Windows keeps a balance of speed and energy use. This is the right default for most PCs."
        } else if guid.eq_ignore_ascii_case(Self::HIGH_PERFORMANCE) {
            "The CPU stays ready to boost. Some games feel steadier. Many games will not change at all."
        } else if guid.eq_ignore_ascii_case(Self::POWER_SAVER) {
            "The PC uses less power and usually runs cooler and quieter."
        } else if guid.eq_ignore_ascii_case(Self::ULTIMATE_PERFORMANCE) {
            "Windows already created this built-in plan. It favors responsiveness over energy use."
        } else {
            "GameTune does not describe custom plans because their contents are unknown."
        }
    }

    pub fn downside(guid: &str) -> &'static str {
        if guid.eq_ignore_ascii_case(Self::BALANCED) {
            "A few games may boost slightly less than on High performance. That trade-off is usually small."
        } else if guid.eq_ignore_ascii_case(Self::HIGH_PERFORMANCE) {
            "More heat, fan noise, and energy use. On a laptop the battery drains faster."
        } else if guid.eq_ignore_ascii_case(Self::POWER_SAVER) {
            "Games can run slower, and the CPU may take longer to reach full speed."
        } else if guid.eq_ignore_ascii_case(Self::ULTIMATE_PERFORMANCE) {
            "Higher heat and power draw. GameTune will not create this plan if Windows does not already have it."
        } else {
            "Custom and OEM plans can change hidden power limits. GameTune will not activate them."
        }
    }
}

pub struct PlanDecision {
    pub can_apply: bool,
    pub block_reason: &'static str,
}

pub struct PowerPlanPolicy;

impl PowerPlanPolicy {
    pub fn decide(guid: &str, is_active: bool, has_battery: Option<bool>) -> PlanDecision {
        if !BuiltInPowerPlans::is_built_in(guid) {
            return PlanDecision {
                can_apply: false,
                block_reason: "Custom or OEM plan. GameTune will not activate it.",
            };
        }
        if is_active {
            return PlanDecision {
                can_apply: false,
                block_reason: "Already active.",
            };
        }
        if BuiltInPowerPlans::is_aggressive(guid) && has_battery != Some(false) {
            return PlanDecision {
                can_apply: false,
                block_reason: match has_battery {
                    Some(true) => "This PC has a battery. GameTune will not switch it to a high-power plan.",
                    _ => "GameTune could not tell whether this PC has a battery, so it will not switch to a high-power plan.",
                },
            };
        }
        PlanDecision {
            can_apply: true,
            block_reason: "",
        }
    }
}

pub struct AppClassifier;

impl AppClassifier {
    const SECURITY_TOKENS: [&'static str; 22] = [
        "defender", "windows security", "firewall", "antivirus", "anti-virus",
        "malwarebytes", "eset", "kaspersky", "bitdefender", "avast", "avg ",
        "mcafee", "norton", "crowdstrike", "sentinelone", "sophos", "trend micro",
        "webroot", "vipre", "f-secure", "panda dome", "avira",
    ];

    const HARDWARE_TOKENS: [&'static str; 33] = [
        "nvidia", "geforce", "amd software", "radeon", "intel(r)", "intel graphics",
        "intel driver", "realtek", "bluetooth", "chipset", "thunderbolt", "displaylink",
        "logitech", "dell", "supportassist", "lenovo", "vantage", "alienware",
        "armoury", "armory crate", "myasus", "asus", "dragon center", "nahimic",
        "killer", "steelseries", "corsair", "razer", "synapse", "hp ", "omen",
        "acer", "msi center",
    ];

    pub fn classify(name: &str, publisher: &str) -> AppKind {
        let text = format!("{name} {publisher}").to_lowercase();
        if Self::SECURITY_TOKENS.iter().any(|t| text.contains(t)) {
            AppKind::Security
        } else if Self::HARDWARE_TOKENS.iter().any(|t| text.contains(t)) {
            AppKind::DriverOrOem
        } else {
            AppKind::Optional
        }
    }

    pub fn advice(kind: AppKind) -> &'static str {
        match kind {
            AppKind::Security => "Security software. Leave it installed. GameTune will not remove it.",
            AppKind::DriverOrOem => "Driver or hardware utility. Leave it installed unless the device maker says otherwise.",
            AppKind::Optional => "Ordinary installed app. If you do not use it, uninstall it yourself in Windows Settings. GameTune will not remove it.",
        }
    }
}

pub struct TempPathRules;

impl TempPathRules {
    const BLOCKED_DIR_NAMES: [&'static str; 24] = [
        "shader", "shaders", "dxcache", "glcache", "d3dscache", "nvidiacorporation",
        "nvidia", "amd", "steam", "epic", "unity", "crashpad", "chrome", "chromium",
        "edge", "msedge", "firefox", "brave", "opera", "vivaldi", "discord",
        "spotify", "battleye", "easyanticheat",
    ];

    pub fn is_blocked_directory(dir_name: &str) -> bool {
        let low = dir_name.to_lowercase();
        Self::BLOCKED_DIR_NAMES.iter().any(|b| low.contains(b))
    }
}

pub struct TempPathGuard;

impl TempPathGuard {
    pub fn is_under_root(root: &Path, candidate: &Path) -> bool {
        let root_norm = Self::normalize_for_prefix(root);
        let cand_norm = Self::normalize_for_prefix(candidate);
        if cand_norm == root_norm {
            return true;
        }
        let mut with_sep = root_norm;
        if !with_sep.ends_with('\\') && !with_sep.ends_with('/') {
            with_sep.push('\\');
        }
        cand_norm.starts_with(&with_sep)
    }

    pub fn has_blocked_or_parent_segment(root: &Path, file: &Path) -> bool {
        let Ok(rel) = file.strip_prefix(root) else {
            return true;
        };
        let parts: Vec<_> = rel
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(s) => s.to_str().map(str::to_string),
                std::path::Component::CurDir => Some(".".to_string()),
                std::path::Component::ParentDir => Some("..".to_string()),
                _ => Some("".to_string()),
            })
            .collect();
        if parts.is_empty() {
            return true;
        }
        for (i, seg) in parts.iter().enumerate() {
            if seg == "." || seg == ".." || seg.is_empty() {
                return true;
            }
            let is_dir = i < parts.len() - 1;
            if is_dir && TempPathRules::is_blocked_directory(seg) {
                return true;
            }
        }
        false
    }

    fn normalize_for_prefix(p: &Path) -> String {
        let mut out = Vec::<String>::new();
        for comp in p.components() {
            match comp {
                std::path::Component::ParentDir => {
                    out.pop();
                }
                std::path::Component::CurDir => {}
                std::path::Component::Prefix(pre) => {
                    out.push(pre.as_os_str().to_string_lossy().to_lowercase());
                }
                std::path::Component::RootDir => {}
                std::path::Component::Normal(s) => {
                    out.push(s.to_string_lossy().to_lowercase());
                }
            }
        }
        out.join("\\").trim_end_matches('\\').to_string()
    }
}

#[derive(Debug, Clone)]
pub struct VolumeRecycleSetting {
    pub volume_key: String,
    pub nuke_on_delete: Option<u32>,
    pub max_capacity: Option<u32>,
}

pub struct RecycleBinPolicyEvaluator;

impl RecycleBinPolicyEvaluator {
    pub fn get_blocking_reason(
        policy_disabled_cu: bool,
        policy_disabled_lm: bool,
        root_nuke_on_delete: Option<u32>,
        volume_settings: &[VolumeRecycleSetting],
        target_volume_guid: Option<&str>,
    ) -> Option<&'static str> {
        if policy_disabled_cu || policy_disabled_lm {
            return Some("The Recycle Bin is turned off by policy. GameTune will not permanently delete temporary files.");
        }
        if root_nuke_on_delete == Some(1) {
            return Some("Windows is set to permanently delete files. GameTune will not clean Temp unless the Recycle Bin can keep them.");
        }

        if let Some(target) = target_volume_guid.filter(|s| !s.trim().is_empty()) {
            let target_low = target.to_lowercase();
            if let Some(matched) = volume_settings
                .iter()
                .find(|v| v.volume_key.to_lowercase().contains(&target_low))
            {
                if matched.nuke_on_delete == Some(1) {
                    return Some("The Recycle Bin is set to immediately delete files on this drive. GameTune will not clean Temp.");
                }
                if matches!(matched.max_capacity, Some(c) if c == 0) {
                    return Some("The Recycle Bin size on this drive is 0 MB. GameTune will not clean Temp.");
                }
            }
        } else {
            for v in volume_settings {
                if v.nuke_on_delete == Some(1) {
                    return Some("A drive has Recycle Bin immediate delete enabled. GameTune will not clean Temp until it can verify the Temp drive uses the Recycle Bin.");
                }
            }
        }
        None
    }
}

pub fn is_valid_guid_text(s: &str) -> bool {
    let bytes = s.trim().as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if idx == 8 || idx == 13 || idx == 18 || idx == 23 {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

pub struct ActionReconciler;

impl ActionReconciler {
    pub fn reconcile_power_switch(record: &mut ActionRecord, active_guid: Option<&str>) -> bool {
        if record.category != "SwitchPowerPlan"
            || (record.result != "Pending" && record.result != "Interrupted")
        {
            return false;
        }
        let before = Self::first_token(record.before_state.as_deref());
        let after = Self::first_token(record.after_state.as_deref());
        if record.result == "Interrupted"
            && !Self::matches(active_guid, before)
            && !Self::matches(active_guid, after)
        {
            return false;
        }
        if Self::matches(active_guid, after) {
            record.result = "Succeeded".to_string();
            record.rollback_available = true;
            record.detail = "Reconciled after an interrupted update. The active plan matches the plan GameTune requested.".to_string();
            return true;
        }
        if Self::matches(active_guid, before) {
            record.result = "Failed".to_string();
            record.rollback_available = false;
            record.detail = "Reconciled. Windows was still on the previous plan, so the switch did not finish.".to_string();
            return true;
        }
        record.result = "Interrupted".to_string();
        record.rollback_available = before.is_some_and(is_valid_guid_text);
        record.detail = "The switch was interrupted and the active plan matches neither saved value. Restore returns to the saved previous plan if it still exists.".to_string();
        true
    }

    pub fn reconcile_temp_cleanup(record: &mut ActionRecord) -> bool {
        if record.category != "CleanTemp" || record.result != "Pending" {
            return false;
        }
        record.result = "Interrupted".to_string();
        record.rollback_available = false;
        record.detail = "Cleanup was interrupted. Some files may already be in the Recycle Bin. GameTune did not continue the delete.".to_string();
        true
    }

    fn matches(a: Option<&str>, b: Option<&str>) -> bool {
        match (a, b) {
            (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
            _ => false,
        }
    }

    fn first_token(val: Option<&str>) -> Option<&str> {
        let s = val?.trim();
        if s.is_empty() {
            return None;
        }
        let tok = s.split('|').next().unwrap_or("").trim();
        if tok.is_empty() { None } else { Some(tok) }
    }
}

pub struct GamingConfigParser;

impl GamingConfigParser {
    pub fn evaluate_game_mode(status: &str) -> ReadinessItem {
        match status {
            "On" => ReadinessItem {
                name: "Windows Game Mode".into(),
                status: "On".into(),
                tone: ReadinessTone::Ok,
                detail: "Prioritizes foreground games and pauses background Windows Update restarts.".into(),
            },
            "Off" => ReadinessItem {
                name: "Windows Game Mode".into(),
                status: "Off".into(),
                tone: ReadinessTone::Warn,
                detail: "Turning Game Mode On in Windows Settings is recommended for most modern games.".into(),
            },
            _ => ReadinessItem {
                name: "Windows Game Mode".into(),
                status: "Unverified".into(),
                tone: ReadinessTone::Info,
                detail: "Could not confirm Game Mode state. Check Windows Gaming settings.".into(),
            },
        }
    }

    pub fn evaluate_hags(hw_sch_mode: Option<u32>) -> ReadinessItem {
        match hw_sch_mode {
            Some(2) => ReadinessItem {
                name: "Hardware GPU Scheduling".into(),
                status: "On".into(),
                tone: ReadinessTone::Ok,
                detail: "HAGS is enabled (HwSchMode=2), reducing GPU scheduling latency on supported GPUs.".into(),
            },
            Some(1) => ReadinessItem {
                name: "Hardware GPU Scheduling".into(),
                status: "Off".into(),
                tone: ReadinessTone::Info,
                detail: "HAGS is off. You can toggle it in Windows Graphics settings (requires restart).".into(),
            },
            _ => ReadinessItem {
                name: "Hardware GPU Scheduling".into(),
                status: "Default / Unset".into(),
                tone: ReadinessTone::Info,
                detail: "HAGS registry override is not set; Windows uses the driver default.".into(),
            },
        }
    }

    pub fn evaluate_windowed_optimizations(global_settings: Option<&str>) -> ReadinessItem {
        if let Some(s) = global_settings {
            if s.to_lowercase().contains("swapeffectupgradeenable=1") {
                return ReadinessItem {
                    name: "Windowed Game Optimizations".into(),
                    status: "On".into(),
                    tone: ReadinessTone::Ok,
                    detail: "Flip-model presentation upgrade is enabled for borderless/windowed DX10/DX11 games.".into(),
                };
            }
        }
        ReadinessItem {
            name: "Windowed Game Optimizations".into(),
            status: "Off / Default".into(),
            tone: ReadinessTone::Info,
            detail: "Enable 'Optimizations for windowed games' in Windows Graphics settings for lower borderless latency.".into(),
        }
    }

    pub fn evaluate_memory_headroom(used_pct: Option<f64>) -> ReadinessItem {
        match used_pct {
            None => ReadinessItem {
                name: "Memory Headroom".into(),
                status: "Unknown".into(),
                tone: ReadinessTone::Info,
                detail: "Could not measure live RAM usage.".into(),
            },
            Some(u) if u >= 85.0 => ReadinessItem {
                name: "Memory Headroom".into(),
                status: format!("{u:.0}% used"),
                tone: ReadinessTone::Warn,
                detail: "Memory usage is high. Clear unused RAM or close background apps before launching a game.".into(),
            },
            Some(u) if u >= 70.0 => ReadinessItem {
                name: "Memory Headroom".into(),
                status: format!("{u:.0}% used"),
                tone: ReadinessTone::Info,
                detail: "Moderate memory usage. Closing unused browser tabs can free extra headroom.".into(),
            },
            Some(u) => ReadinessItem {
                name: "Memory Headroom".into(),
                status: format!("{u:.0}% used"),
                tone: ReadinessTone::Ok,
                detail: "Plenty of free RAM is available for gaming.".into(),
            },
        }
    }

    pub fn describe_gpu_preference(raw: &str) -> &'static str {
        let low = raw.to_lowercase();
        if low.contains("gpupreference=2") {
            "High performance"
        } else if low.contains("gpupreference=1") {
            "Power saving"
        } else if low.contains("gpupreference=0") {
            "Let Windows decide"
        } else {
            "Custom flags"
        }
    }

    pub fn set_windowed_optimization_flag(current: Option<&str>, enable: bool) -> String {
        let mut parts: Vec<String> = current
            .unwrap_or("")
            .split(';')
            .filter(|p| !p.is_empty() && !p.to_lowercase().starts_with("swapeffectupgradeenable="))
            .map(|s| s.to_string())
            .collect();
        if enable {
            parts.push("SwapEffectUpgradeEnable=1".to_string());
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("{};", parts.join(";"))
        }
    }
}

pub struct KnownBloatSpec {
    pub prefix: &'static str,
    pub display_name: &'static str,
    pub category: &'static str,
    pub reason: &'static str,
}

pub struct BloatwareCatalog;

impl BloatwareCatalog {
    const PROTECTED_PREFIXES: [&'static str; 21] = [
        "Microsoft.WindowsStore", "Microsoft.StorePurchaseApp", "Microsoft.GamingApp",
        "Microsoft.GamingServices", "Microsoft.XboxIdentityProvider", "Microsoft.Xbox.TCUI",
        "Microsoft.XboxSpeechToTextOverlay", "Microsoft.DesktopAppInstaller",
        "Microsoft.VCLibs", "Microsoft.UI.Xaml", "Microsoft.NET", "Microsoft.WindowsTerminal",
        "Microsoft.SecHealthUI", "Microsoft.Windows.ShellExperienceHost", "Microsoft.Windows.StartMenuExperienceHost",
        "Microsoft.MicrosoftEdge", "Microsoft.WebView2", "Microsoft.Paint",
        "Microsoft.WindowsNotepad", "Microsoft.WindowsCalculator", "Microsoft.ScreenSketch",
    ];

    const SAFE_OPTIONAL: [KnownBloatSpec; 24] = [
        KnownBloatSpec { prefix: "Clipchamp.Clipchamp", display_name: "Microsoft Clipchamp", category: "Media / Promo", reason: "Preinstalled video editor that runs background updates if unused." },
        KnownBloatSpec { prefix: "Microsoft.BingNews", display_name: "Microsoft News", category: "News / Ads", reason: "Preinstalled news app with background tile/feed refreshes." },
        KnownBloatSpec { prefix: "Microsoft.BingWeather", display_name: "MSN Weather", category: "Widget / Feed", reason: "Preinstalled weather app." },
        KnownBloatSpec { prefix: "Microsoft.BingSearch", display_name: "Microsoft Bing Search", category: "Search / Promo", reason: "Optional Bing web search integration package." },
        KnownBloatSpec { prefix: "Microsoft.GetHelp", display_name: "Get Help", category: "Support", reason: "Optional Microsoft support troubleshooter app." },
        KnownBloatSpec { prefix: "Microsoft.Getstarted", display_name: "Microsoft Tips", category: "Tips / Ads", reason: "Preinstalled Windows tips and suggestions app." },
        KnownBloatSpec { prefix: "Microsoft.MicrosoftOfficeHub", display_name: "Microsoft 365 (Office Hub)", category: "Promo", reason: "Web shortcut/promo hub for Microsoft 365." },
        KnownBloatSpec { prefix: "Microsoft.MicrosoftSolitaireCollection", display_name: "Microsoft Solitaire Collection", category: "Preinstalled Game", reason: "Ad-supported preinstalled card games." },
        KnownBloatSpec { prefix: "Microsoft.People", display_name: "Microsoft People", category: "Legacy Social", reason: "Legacy Windows contacts integration app." },
        KnownBloatSpec { prefix: "Microsoft.PowerAutomateDesktop", display_name: "Power Automate", category: "Automation", reason: "Optional desktop automation suite." },
        KnownBloatSpec { prefix: "Microsoft.Todos", display_name: "Microsoft To Do", category: "Productivity", reason: "Optional task list app (safe to remove if unused)." },
        KnownBloatSpec { prefix: "Microsoft.WindowsFeedbackHub", display_name: "Feedback Hub", category: "Telemetry UI", reason: "Optional Windows feedback submission app." },
        KnownBloatSpec { prefix: "Microsoft.YourPhone", display_name: "Phone Link", category: "Background Sync", reason: "Phone sync app; stays active in background if configured." },
        KnownBloatSpec { prefix: "Microsoft.ZuneMusic", display_name: "Windows Media Player / Groove", category: "Media", reason: "Optional media player app." },
        KnownBloatSpec { prefix: "Microsoft.ZuneVideo", display_name: "Movies & TV", category: "Media", reason: "Optional store video player." },
        KnownBloatSpec { prefix: "MicrosoftTeams", display_name: "Microsoft Teams (Personal)", category: "Chat", reason: "Consumer Teams client that often auto-starts." },
        KnownBloatSpec { prefix: "MSTeams", display_name: "Microsoft Teams", category: "Chat", reason: "Teams desktop app package." },
        KnownBloatSpec { prefix: "Microsoft.549981C3F5F10", display_name: "Cortana", category: "Legacy Assistant", reason: "Discontinued Cortana UWP app." },
        KnownBloatSpec { prefix: "Microsoft.MixedReality.Portal", display_name: "Mixed Reality Portal", category: "VR", reason: "Windows Mixed Reality portal (only needed for WMR headsets)." },
        KnownBloatSpec { prefix: "SpotifyAB.SpotifyMusic", display_name: "Spotify (Store)", category: "Promo / Media", reason: "Preinstalled Spotify Store stub/app." },
        KnownBloatSpec { prefix: "Disney.37853FC22B2CE", display_name: "Disney+", category: "Promo / Media", reason: "Preinstalled streaming promo app." },
        KnownBloatSpec { prefix: "BytedancePte.Ltd.TikTok", display_name: "TikTok", category: "Promo / Social", reason: "Preinstalled social media app." },
        KnownBloatSpec { prefix: "5319275A.WhatsAppDesktop", display_name: "WhatsApp", category: "Chat", reason: "Store WhatsApp client." },
        KnownBloatSpec { prefix: "king.com.", display_name: "King Casual Games (Candy Crush)", category: "Preinstalled Game", reason: "Preinstalled casual game bundle." },
    ];

    pub fn is_protected(package_name: &str) -> bool {
        let low = package_name.to_lowercase();
        Self::PROTECTED_PREFIXES
            .iter()
            .any(|p| low.starts_with(&p.to_lowercase()))
    }

    pub fn match_safe_candidate(package_name: &str, full_name: &str) -> Option<BloatAppCandidate> {
        if package_name.trim().is_empty() || full_name.trim().is_empty() {
            return None;
        }
        if Self::is_protected(package_name) {
            return None;
        }
        let low = package_name.to_lowercase();
        for spec in &Self::SAFE_OPTIONAL {
            if low.starts_with(&spec.prefix.to_lowercase()) {
                return Some(BloatAppCandidate {
                    package_name: package_name.to_string(),
                    display_name: spec.display_name.to_string(),
                    category: spec.category.to_string(),
                    reason: spec.reason.to_string(),
                    full_name: full_name.to_string(),
                });
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvancedTweakKind {
    ServiceDisable,
    NetworkThrottling,
    GamePriority,
    HibernateOff,
}

#[derive(Debug, Clone, Copy)]
pub struct AdvancedTweakSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub kind: AdvancedTweakKind,
    pub target_name: &'static str,
    pub improves: &'static str,
    pub disables: &'static str,
}

pub struct AdvancedTweakCatalog;

impl AdvancedTweakCatalog {
    pub const ALL: [AdvancedTweakSpec; 10] = [
        AdvancedTweakSpec {
            id: "svc_sysmain",
            name: "Disable SysMain (Superfetch)",
            category: "Service · Disk & RAM",
            kind: AdvancedTweakKind::ServiceDisable,
            target_name: "SysMain",
            improves: "Stops Windows from preloading apps into RAM and scanning disk in the background, cutting SSD/HDD stutter.",
            disables: "App pre-caching into RAM (cold app launches may take ~0.1s longer; Sleep/gaming unaffected).",
        },
        AdvancedTweakSpec {
            id: "svc_wsearch",
            name: "Disable Windows Search Indexer",
            category: "Service · Disk & CPU",
            kind: AdvancedTweakKind::ServiceDisable,
            target_name: "WSearch",
            improves: "Stops background file indexing from causing random disk and CPU spikes while gaming.",
            disables: "Instant indexed search in File Explorer & Outlook (file search still works, just slower).",
        },
        AdvancedTweakSpec {
            id: "svc_diagtrack",
            name: "Disable Telemetry Service (DiagTrack)",
            category: "Service · CPU & Network",
            kind: AdvancedTweakKind::ServiceDisable,
            target_name: "DiagTrack",
            improves: "Stops Connected User Experiences and Telemetry background logging and network uploads.",
            disables: "Microsoft diagnostic usage & feedback reporting.",
        },
        AdvancedTweakSpec {
            id: "svc_spooler",
            name: "Disable Print Spooler",
            category: "Service · Memory",
            kind: AdvancedTweakKind::ServiceDisable,
            target_name: "Spooler",
            improves: "Frees background memory and stops print-queue polling on gaming PCs without a printer.",
            disables: "All physical printing and 'Microsoft Print to PDF' until re-enabled.",
        },
        AdvancedTweakSpec {
            id: "svc_mapsbroker",
            name: "Disable Downloaded Maps Manager",
            category: "Service · Background",
            kind: AdvancedTweakKind::ServiceDisable,
            target_name: "MapsBroker",
            improves: "Stops background update checks for Windows Offline Maps.",
            disables: "Automatic background downloads for Windows Maps offline maps.",
        },
        AdvancedTweakSpec {
            id: "svc_retaildemo",
            name: "Disable Retail Demo Service",
            category: "Service · Background",
            kind: AdvancedTweakKind::ServiceDisable,
            target_name: "RetailDemo",
            improves: "Ensures the Windows kiosk Retail Demo service stays disabled.",
            disables: "Store kiosk demo mode (unused on personal PCs).",
        },
        AdvancedTweakSpec {
            id: "svc_remoteregistry",
            name: "Disable Remote Registry",
            category: "Service · Hardening",
            kind: AdvancedTweakKind::ServiceDisable,
            target_name: "RemoteRegistry",
            improves: "Prevents remote registry connections and disables its background listener.",
            disables: "Remote editing of this PC's registry over the network.",
        },
        AdvancedTweakSpec {
            id: "adv_net_throttle",
            name: "Remove Network Throttling Limit",
            category: "Network · System",
            kind: AdvancedTweakKind::NetworkThrottling,
            target_name: "NetworkThrottlingIndex",
            improves: "Removes Windows' 10-packets/ms multimedia throttling cap for steadier online packet delivery.",
            disables: "Default Windows background multimedia packet prioritization bias.",
        },
        AdvancedTweakSpec {
            id: "adv_game_priority",
            name: "Boost Game CPU & GPU Scheduler Priority",
            category: "CPU · System",
            kind: AdvancedTweakKind::GamePriority,
            target_name: "MMCSS_Games",
            improves: "Raises Windows Multimedia Class Scheduler priority for active games (GPU Priority 8, Priority 6).",
            disables: "Reserves slightly less CPU headroom for background low-priority tasks while gaming.",
        },
        AdvancedTweakSpec {
            id: "adv_hibernate_off",
            name: "Disable Hibernation (Free C: Drive Space)",
            category: "Storage · Power",
            kind: AdvancedTweakKind::HibernateOff,
            target_name: "HibernateEnabled",
            improves: "Removes hiberfil.sys to free several GB of SSD space and stop hibernation disk writes.",
            disables: "Windows Hibernate mode and Fast Startup (regular Sleep continues to work).",
        },
    ];

    pub fn find(id: &str) -> Option<&'static AdvancedTweakSpec> {
        Self::ALL.iter().find(|s| s.id.eq_ignore_ascii_case(id))
    }

    pub fn is_protected_service(service_name: &str) -> bool {
        const PROTECTED: [&str; 15] = [
            "WinDefend", "wscsvc", "mpssvc", "wuauserv", "AudioSrv",
            "Dhcp", "Dnscache", "RpcSs", "EventLog",
            "XblAuthManager", "XblGameSave", "XboxGipSvc", "XboxNetApiSvc",
            "GamingServices", "GamingServicesNet",
        ];
        PROTECTED.iter().any(|p| p.eq_ignore_ascii_case(service_name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn temp_root_itself_is_inside_root() {
        let root = PathBuf::from(r"C:\Users\Test\AppData\Local\Temp\gametune-audit-root");
        assert!(TempPathGuard::is_under_root(&root, &root));
    }

    #[test]
    fn sibling_folder_is_not_inside_root() {
        let root = PathBuf::from(r"C:\Users\Test\AppData\Local\Temp");
        let sibling = PathBuf::from(r"C:\Users\Test\AppData\Local\Temp2\secret.txt");
        assert!(!TempPathGuard::is_under_root(&root, &sibling));
    }

    #[test]
    fn parent_traversal_and_blocked_dirs_rejected_while_standalone_filename_allowed() {
        let root = PathBuf::from(r"C:\Users\Test\AppData\Local\Temp");
        let escape = PathBuf::from(r"C:\Users\Test\Documents\keep.txt");
        assert!(TempPathGuard::has_blocked_or_parent_segment(&root, &escape));
        assert!(TempPathGuard::has_blocked_or_parent_segment(
            &root,
            &root.join("NVIDIA").join("DXCache").join("a.bin")
        ));
        assert!(TempPathGuard::has_blocked_or_parent_segment(
            &root,
            &root.join("chrome").join("profile.tmp")
        ));
        assert!(!TempPathGuard::has_blocked_or_parent_segment(
            &root,
            &root.join("chrome_installer.tmp")
        ));
    }

    #[test]
    fn high_performance_blocked_when_battery_present_or_unknown() {
        assert!(!PowerPlanPolicy::decide(BuiltInPowerPlans::HIGH_PERFORMANCE, false, Some(true)).can_apply);
        assert!(!PowerPlanPolicy::decide(BuiltInPowerPlans::ULTIMATE_PERFORMANCE, false, None).can_apply);
        assert!(PowerPlanPolicy::decide(BuiltInPowerPlans::HIGH_PERFORMANCE, false, Some(false)).can_apply);
        assert!(!PowerPlanPolicy::decide(BuiltInPowerPlans::BALANCED, true, Some(false)).can_apply);
        assert!(!PowerPlanPolicy::decide("11111111-1111-1111-1111-111111111111", false, Some(false)).can_apply);
    }

    #[test]
    fn security_and_driver_apps_classified_safely() {
        assert_eq!(AppClassifier::classify("Windows Security", "Microsoft"), AppKind::Security);
        assert_eq!(AppClassifier::classify("NVIDIA Graphics Driver", "NVIDIA"), AppKind::DriverOrOem);
        assert_eq!(AppClassifier::classify("Notepad++", "Don Ho"), AppKind::Optional);
    }

    #[test]
    fn action_reconciler_handles_interrupted_switches_and_custom_prior_guid() {
        let mut r = ActionRecord {
            id: "1".into(),
            utc: "2026-01-01T00:00:00Z".into(),
            category: "SwitchPowerPlan".into(),
            summary: "Switch".into(),
            target: None,
            before_state: Some(format!("{}|Balanced", BuiltInPowerPlans::BALANCED)),
            after_state: Some(format!("{}|Power saver", BuiltInPowerPlans::POWER_SAVER)),
            result: "Pending".into(),
            rollback_available: false,
            detail: "".into(),
        };
        assert!(ActionReconciler::reconcile_power_switch(&mut r, Some(BuiltInPowerPlans::POWER_SAVER)));
        assert_eq!(r.result, "Succeeded");
        assert!(r.rollback_available);

        let mut custom = ActionRecord {
            id: "2".into(),
            utc: "2026-01-01T00:00:00Z".into(),
            category: "SwitchPowerPlan".into(),
            summary: "Switch".into(),
            target: None,
            before_state: Some("11111111-1111-1111-1111-111111111111|Atlas".into()),
            after_state: Some(format!("{}|Balanced", BuiltInPowerPlans::BALANCED)),
            result: "Pending".into(),
            rollback_available: false,
            detail: "".into(),
        };
        assert!(ActionReconciler::reconcile_power_switch(&mut custom, None));
        assert_eq!(custom.result, "Interrupted");
        assert!(custom.rollback_available);
    }

    #[test]
    fn interrupted_cleanup_never_claims_success() {
        let mut r = ActionRecord {
            id: "3".into(),
            utc: "2026-01-01T00:00:00Z".into(),
            category: "CleanTemp".into(),
            summary: "Clean".into(),
            target: None,
            before_state: None,
            after_state: None,
            result: "Pending".into(),
            rollback_available: true,
            detail: "".into(),
        };
        assert!(ActionReconciler::reconcile_temp_cleanup(&mut r));
        assert_eq!(r.result, "Interrupted");
        assert!(!r.rollback_available);
        assert!(!ActionReconciler::reconcile_temp_cleanup(&mut r));
    }

    #[test]
    fn recycle_bin_policy_blocks_per_volume_nuke_and_zero_capacity() {
        let nuke = [VolumeRecycleSetting {
            volume_key: "{11111111-1111-1111-1111-111111111111}".into(),
            nuke_on_delete: Some(1),
            max_capacity: Some(1000),
        }];
        assert!(RecycleBinPolicyEvaluator::get_blocking_reason(false, false, None, &nuke, Some("{11111111-1111-1111-1111-111111111111}")).is_some());

        let zero = [VolumeRecycleSetting {
            volume_key: "{11111111-1111-1111-1111-111111111111}".into(),
            nuke_on_delete: Some(0),
            max_capacity: Some(0),
        }];
        assert!(RecycleBinPolicyEvaluator::get_blocking_reason(false, false, None, &zero, Some("{11111111-1111-1111-1111-111111111111}")).is_some());

        let ok = [VolumeRecycleSetting {
            volume_key: "{11111111-1111-1111-1111-111111111111}".into(),
            nuke_on_delete: Some(0),
            max_capacity: Some(26402),
        }];
        assert!(RecycleBinPolicyEvaluator::get_blocking_reason(false, false, None, &ok, Some("{11111111-1111-1111-1111-111111111111}")).is_none());
    }

    #[test]
    fn gaming_config_parser_and_bloat_and_advanced_catalog_enforce_safety() {
        assert_eq!(GamingConfigParser::evaluate_game_mode("On").tone, ReadinessTone::Ok);
        assert_eq!(GamingConfigParser::evaluate_hags(Some(2)).tone, ReadinessTone::Ok);
        assert_eq!(GamingConfigParser::evaluate_memory_headroom(Some(90.0)).tone, ReadinessTone::Warn);
        let added = GamingConfigParser::set_windowed_optimization_flag(Some("VRROptimizeEnable=1;"), true);
        assert!(added.contains("SwapEffectUpgradeEnable=1"));
        assert!(added.contains("VRROptimizeEnable=1"));

        assert!(BloatwareCatalog::is_protected("Microsoft.WindowsStore"));
        assert!(BloatwareCatalog::is_protected("Microsoft.GamingServices"));
        assert!(BloatwareCatalog::match_safe_candidate("Microsoft.WindowsStore", "Microsoft.WindowsStore_1.0").is_none());
        assert!(BloatwareCatalog::match_safe_candidate("Clipchamp.Clipchamp", "Clipchamp.Clipchamp_2.0").is_some());

        assert!(AdvancedTweakCatalog::is_protected_service("WinDefend"));
        assert!(AdvancedTweakCatalog::is_protected_service("XblAuthManager"));
        assert!(AdvancedTweakCatalog::is_protected_service("GamingServices"));
        for spec in AdvancedTweakCatalog::ALL {
            assert!(AdvancedTweakCatalog::find(spec.id).is_some());
            assert!(!spec.improves.is_empty());
            assert!(!spec.disables.is_empty());
            if spec.kind == AdvancedTweakKind::ServiceDisable {
                assert!(!AdvancedTweakCatalog::is_protected_service(spec.target_name));
            }
        }
    }

    #[test]
    fn temp_classification_separates_unreadable_from_recent_and_protected() {
        let now = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(10_000);
        let cutoff = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(5_000);
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000);

        assert_eq!(
            classify_temp_file(false, false, Some(old), cutoff, 4096),
            TempCandidateStatus::Ready(4096)
        );
        assert_eq!(
            classify_temp_file(false, false, Some(now), cutoff, 128),
            TempCandidateStatus::Recent
        );
        assert_eq!(
            classify_temp_file(false, false, None, cutoff, 128),
            TempCandidateStatus::Unreadable
        );
        assert_eq!(
            classify_temp_file(true, false, Some(old), cutoff, 0),
            TempCandidateStatus::Protected
        );
        assert_eq!(
            classify_temp_file(false, true, Some(old), cutoff, 100),
            TempCandidateStatus::Protected
        );
    }

    #[test]
    fn temp_cleanup_aggregator_reports_counts_bytes_and_errors() {
        let errs = vec![
            r"C:\Temp\lock.tmp: File is locked (ERROR_SHARING_VIOLATION)".to_string(),
            r"C:\Temp\deny.tmp: Access denied (ERROR_ACCESS_DENIED)".to_string(),
        ];
        let res = TempCleanupAggregator::summarize(3, 1, 2, 1_536, errs.clone());
        assert_eq!(res.moved_count, 3);
        assert_eq!(res.skipped_count, 1);
        assert_eq!(res.failed_count, 2);
        assert_eq!(res.bytes_reclaimed, 1_536);
        assert_eq!(res.errors, errs);
        assert!(res.detail.contains("Moved 3 file(s)"));
        assert!(res.detail.contains("1 skipped, 2 failed"));
        assert_eq!(format_shfileop_code(32), "File is locked / in use by another process (ERROR_SHARING_VIOLATION)");
    }

    #[test]
    fn registry_string_decoder_validates_type_and_decodes_utf16() {
        let utf16: Vec<u8> = "C:\\Games\\app.exe\0"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(
            decode_registry_string_bytes(1, &utf16).as_deref(),
            Some("C:\\Games\\app.exe")
        );
        assert_eq!(
            decode_registry_string_bytes(2, &utf16).as_deref(),
            Some("C:\\Games\\app.exe")
        );
        // REG_DWORD = 4 must not be decoded as string
        assert_eq!(decode_registry_string_bytes(4, &utf16), None);
    }

    #[test]
    fn advanced_tweak_verification_checks_live_values_and_catches_mismatch() {
        assert!(verify_advanced_state_matches(
            AdvancedTweakKind::ServiceDisable,
            true,
            Some(4),
            None,
            None
        )
        .is_ok());
        assert!(verify_advanced_state_matches(
            AdvancedTweakKind::ServiceDisable,
            true,
            Some(2),
            None,
            None
        )
        .is_err());
        assert!(verify_advanced_state_matches(
            AdvancedTweakKind::NetworkThrottling,
            true,
            Some(0xFFFF_FFFF),
            None,
            None
        )
        .is_ok());
        assert!(verify_advanced_state_matches(
            AdvancedTweakKind::NetworkThrottling,
            false,
            None,
            None,
            None
        )
        .is_ok());
        assert!(verify_advanced_state_matches(
            AdvancedTweakKind::GamePriority,
            true,
            Some(10),
            Some(6),
            None
        )
        .is_ok());
        assert!(verify_advanced_state_matches(
            AdvancedTweakKind::GamePriority,
            true,
            Some(20),
            Some(2),
            None
        )
        .is_err());
    }

    #[test]
    fn deserializes_legacy_pascal_case_action_record_and_settings() {
        let legacy_actions = r#"[
          {
            "Id": "11111111-1111-1111-1111-111111111111",
            "Utc": "2026-12-17T10:00:00+00:00",
            "Category": "ApplyTweak",
            "Summary": "Enabled Game Mode",
            "BeforeState": "game_mode",
            "AfterState": null,
            "Result": "Succeeded",
            "RollbackAvailable": true,
            "Detail": "Verified"
          }
        ]"#;
        let records: Vec<ActionRecord> = serde_json::from_str(legacy_actions).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, "11111111-1111-1111-1111-111111111111");
        assert_eq!(records[0].result, "Succeeded");
        assert!(records[0].rollback_available);

        let settings: UserSettings = serde_json::from_str(r#"{"LightMode":true}"#).unwrap();
        assert!(settings.light_mode);
    }
}
