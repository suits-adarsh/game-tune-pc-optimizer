use crate::domain::{
    format_bytes, is_valid_guid_text, ActionReconciler, ActionRecord, AdvancedTweakCatalog,
    AutoOptimizeSummary, BackgroundApp, BloatAppCandidate, BuiltInPowerPlans, PowerOverview,
    PowerPlanInfo, PowerPlanPolicy, PowerPlanRow, RamTrimResult, StartupEntry, TempDeleteResult,
    TempPlan, TweakState,
};
use crate::infra::{
    is_current_process_elevated, relaunch_self_as_admin, to_wide, ActionLogStore,
    AdvancedTweaksClient, BackgroundAppProbe, DebloatClient, GameModeProbe, GamingReadinessProbe,
    HardwareProbe, InstalledAppProbe, NetworkProbe, PowerCfgClient, RamOptimizer, StartupProbe,
    TempCleanupIo, UserSettingsStore, WindowsTweaksClient, CREATE_NO_WINDOW,
};
use chrono::Utc;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_CLOSE};

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

fn new_id() -> String {
    let n = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(
        "{}-{:x}",
        Utc::now().timestamp_millis(),
        n ^ (std::process::id() as u64)
    )
}

fn now_utc() -> String {
    Utc::now().to_rfc3339()
}

fn append_checked(log: &ActionLogStore, record: &ActionRecord, warnings: &mut Vec<String>) {
    if let Err(e) = log.append(record) {
        warnings.push(format!("Action log write failed: {e}"));
    }
}

fn update_with_err(log: &ActionLogStore, record: &ActionRecord, primary_err: String) -> String {
    match log.update(record) {
        Ok(()) => primary_err,
        Err(e) => format!("{primary_err} (log update failed: {e})"),
    }
}

pub struct GameTuneServices {
    pub hardware: HardwareProbe,
    pub game_mode: GameModeProbe,
    pub background: BackgroundAppProbe,
    pub apps: InstalledAppProbe,
    pub startup: StartupProbe,
    pub readiness: GamingReadinessProbe,
    pub network: NetworkProbe,
    pub power: SafePowerPlans,
    pub temp: SafeTempCleanup,
    pub user_actions: SafeUserActions,
    pub optimizer: SafeOptimizer,
    pub ram: RamOptimizer,
    pub debloat: DebloatClient,
    pub log: std::sync::Arc<ActionLogStore>,
    pub settings: UserSettingsStore,
}

impl GameTuneServices {
    pub fn create() -> Self {
        let log = std::sync::Arc::new(ActionLogStore::new());
        Self {
            hardware: HardwareProbe,
            game_mode: GameModeProbe,
            background: BackgroundAppProbe,
            apps: InstalledAppProbe,
            startup: StartupProbe,
            readiness: GamingReadinessProbe,
            network: NetworkProbe,
            power: SafePowerPlans::new(log.clone()),
            temp: SafeTempCleanup::new(log.clone()),
            user_actions: SafeUserActions::new(log.clone()),
            optimizer: SafeOptimizer::new(log.clone()),
            ram: RamOptimizer,
            debloat: DebloatClient,
            log,
            settings: UserSettingsStore::new(),
        }
    }

    pub fn is_admin(&self) -> bool {
        is_current_process_elevated()
    }

    pub fn relaunch_as_admin(&self) -> Result<(), String> {
        relaunch_self_as_admin()
    }
}

pub struct SafePowerPlans {
    power: PowerCfgClient,
    hardware: HardwareProbe,
    log: std::sync::Arc<ActionLogStore>,
}

impl SafePowerPlans {
    pub fn new(log: std::sync::Arc<ActionLogStore>) -> Self {
        Self {
            power: PowerCfgClient,
            hardware: HardwareProbe,
            log,
        }
    }

    pub fn load(&self) -> Result<PowerOverview, String> {
        let plans = self.power.list()?;
        let active = plans.iter().find(|p| p.is_active);
        self.reconcile(active.map(|a| a.guid.as_str()));
        let battery = self.hardware.try_has_battery();
        let rows = plans.iter().map(|p| Self::to_row(p, battery)).collect();
        let (can_restore, restore_description) = self.describe_restore(&plans);
        Ok(PowerOverview {
            has_battery: battery,
            active_name: active
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "Unknown".into()),
            active_guid: active.map(|a| a.guid.clone()).unwrap_or_default(),
            plans: rows,
            can_restore,
            restore_description,
        })
    }

    pub fn switch(&self, guid: &str) -> Result<String, String> {
        let overview = self.load()?;
        let row = overview
            .plans
            .iter()
            .find(|p| p.guid.eq_ignore_ascii_case(guid))
            .ok_or_else(|| "That power plan is not on this PC.".to_string())?
            .clone();
        if !row.can_apply {
            return Err(if row.block_reason.trim().is_empty() {
                "GameTune will not switch to that plan.".into()
            } else {
                row.block_reason
            });
        }

        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "SwitchPowerPlan".into(),
            summary: format!("Switch power plan from {} to {}", overview.active_name, row.name),
            target: Some(format!("powercfg /setactive {}", row.guid)),
            before_state: Some(format!("{}|{}", overview.active_guid, overview.active_name)),
            after_state: Some(format!("{}|{}", row.guid, row.name)),
            result: "Pending".into(),
            rollback_available: false,
            detail: "Waiting for powercfg.".into(),
        };
        self.log.append(&record)?;
        if let Err(err) = self.power.set_active(&row.guid) {
            if let Ok(now) = self.power.read_active_guid() {
                if now.eq_ignore_ascii_case(&row.guid) {
                    record.result = "Succeeded".into();
                    record.rollback_available = true;
                    record.detail = format!("The plan is active. A later check reported: {err}");
                    self.log.update(&record).map_err(|e| {
                        format!("Power plan switched ({}), but log update failed: {e}", record.detail)
                    })?;
                    return Ok(format!("Active power plan is now {}. {}", row.name, record.detail));
                }
            }
            record.result = "Failed".into();
            record.rollback_available = false;
            record.detail = err.clone();
            return Err(update_with_err(&self.log, &record, err));
        }
        record.result = "Succeeded".into();
        record.rollback_available = true;
        record.detail = "Active plan verified with powercfg /getactivescheme.".into();
        self.log.update(&record).map_err(|e| {
            format!("The power plan was changed and verified, but the log could not be updated: {e}")
        })?;
        Ok(format!("Active power plan is now {}.", row.name))
    }

    pub fn restore(&self) -> Result<String, String> {
        let plans = self.power.list()?;
        let mut record = self
            .latest_restorable()
            .ok_or_else(|| "There is no saved power plan to restore.".to_string())?;
        let before = record
            .before_state
            .as_deref()
            .ok_or_else(|| "There is no saved power plan to restore.".to_string())?;
        let mut parts = before.splitn(2, '|');
        let guid = parts.next().unwrap_or("").trim().to_lowercase();
        let name = parts.next().unwrap_or(&guid).to_string();
        if !is_valid_guid_text(&guid) {
            return Err("The saved power plan id is invalid. GameTune will not restore it.".into());
        }
        if !plans.iter().any(|p| p.guid.eq_ignore_ascii_case(&guid)) {
            return Err("The saved power plan is no longer on this PC. Nothing was changed.".into());
        }

        let active = plans.iter().find(|p| p.is_active);
        let mut restore_record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "RestorePowerPlan".into(),
            summary: format!("Restore power plan to {name}"),
            target: Some(format!("powercfg /setactive {guid}")),
            before_state: Some(format!(
                "{}|{}",
                active.map(|a| a.guid.as_str()).unwrap_or(""),
                active.map(|a| a.name.as_str()).unwrap_or("")
            )),
            after_state: Some(format!("{guid}|{name}")),
            result: "Pending".into(),
            rollback_available: false,
            detail: String::new(),
        };
        self.log.append(&restore_record)?;
        match self.power.restore_saved_scheme(&guid) {
            Ok(()) => {
                restore_record.result = "Succeeded".into();
                restore_record.detail = "Restored and verified.".into();
                self.log.update(&restore_record)?;
                record.rollback_available = false;
                record.detail = "Restored by a later action.".into();
                self.log.update(&record)?;
                Ok(format!("Restored the previous power plan ({name})."))
            }
            Err(err) => {
                restore_record.result = "Failed".into();
                restore_record.detail = err.clone();
                Err(update_with_err(&self.log, &restore_record, err))
            }
        }
    }

    fn to_row(plan: &PowerPlanInfo, has_battery: Option<bool>) -> PowerPlanRow {
        let decision = PowerPlanPolicy::decide(&plan.guid, plan.is_active, has_battery);
        PowerPlanRow {
            guid: plan.guid.clone(),
            name: plan.name.clone(),
            is_active: plan.is_active,
            can_apply: decision.can_apply,
            block_reason: decision.block_reason.into(),
            benefit: BuiltInPowerPlans::benefit(&plan.guid).into(),
            downside: BuiltInPowerPlans::downside(&plan.guid).into(),
        }
    }

    fn describe_restore(&self, plans: &[PowerPlanInfo]) -> (bool, String) {
        let Some(record) = self.latest_restorable() else {
            return (false, "No previous plan has been saved yet.".into());
        };
        let Some(before) = record.before_state.as_deref() else {
            return (false, "No previous plan has been saved yet.".into());
        };
        let mut parts = before.splitn(2, '|');
        let guid = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or(guid);
        if !plans.iter().any(|p| p.guid.eq_ignore_ascii_case(guid)) {
            return (
                false,
                format!("The saved plan ({name}) is no longer on this PC."),
            );
        }
        (
            true,
            format!("Restore {name}, the plan that was active before the last switch."),
        )
    }

    fn latest_restorable(&self) -> Option<ActionRecord> {
        let mut records = self.log.read_all().ok()?;
        records.retain(|a| {
            a.category == "SwitchPowerPlan"
                && a.rollback_available
                && (a.result == "Succeeded" || a.result == "Interrupted")
        });
        records.sort_by(|a, b| b.utc.cmp(&a.utc));
        records.into_iter().next()
    }

    fn reconcile(&self, active_guid: Option<&str>) {
        let records = match self.log.read_all() {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Action log read error during reconcile: {e}");
                return;
            }
        };
        for mut record in records {
            let prev_res = record.result.clone();
            let prev_rb = record.rollback_available;
            let changed = ActionReconciler::reconcile_power_switch(&mut record, active_guid)
                || ActionReconciler::reconcile_temp_cleanup(&mut record);
            if changed && (record.result != prev_res || record.rollback_available != prev_rb) {
                if let Err(e) = self.log.update(&record) {
                    eprintln!("Action log update failed during reconcile: {e}");
                }
            }
        }
    }
}

pub struct SafeTempCleanup {
    io: TempCleanupIo,
    log: std::sync::Arc<ActionLogStore>,
}

impl SafeTempCleanup {
    pub fn new(log: std::sync::Arc<ActionLogStore>) -> Self {
        Self {
            io: TempCleanupIo,
            log,
        }
    }

    pub fn scan(&self) -> Result<TempPlan, String> {
        self.io.scan()
    }

    pub fn query_recycle_bin_usage(&self) -> (u64, u64) {
        TempCleanupIo::query_recycle_bin_usage()
    }

    pub fn delete(&self, plan: &TempPlan) -> Result<TempDeleteResult, String> {
        if plan.files.is_empty() {
            return Err("There are no temporary files in the preview.".into());
        }
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "CleanTemp".into(),
            summary: format!("Recycle {} temporary files from {}", plan.files.len(), plan.root),
            target: Some(plan.root.clone()),
            before_state: Some(format!("{}|{}|{}", plan.root, plan.files.len(), plan.bytes)),
            after_state: None,
            result: "Pending".into(),
            rollback_available: false,
            detail: "Moving verified files to Windows Recycle Bin via SHFileOperationW.".into(),
        };
        self.log.append(&record)?;
        match self.io.delete_to_recycle_bin(plan) {
            Ok(res) => {
                record.result = if res.failed_count > 0 && res.moved_count == 0 {
                    "Failed".into()
                } else if res.failed_count > 0 || res.skipped_count > 0 {
                    "Partial".into()
                } else {
                    "Succeeded".into()
                };
                record.after_state = Some(format!(
                    "moved={}, skipped={}, failed={}, reclaimed={}",
                    res.moved_count,
                    res.skipped_count,
                    res.failed_count,
                    format_bytes(res.bytes_reclaimed)
                ));
                let mut detail_text = res.detail.clone();
                if !res.errors.is_empty() {
                    detail_text.push_str(" | Errors: ");
                    detail_text.push_str(
                        &res.errors
                            .iter()
                            .take(5)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("; "),
                    );
                }
                record.detail = detail_text;
                self.log.update(&record)?;
                Ok(res)
            }
            Err(err) => {
                record.result = "Failed".into();
                record.detail = err.clone();
                Err(update_with_err(&self.log, &record, err))
            }
        }
    }
}

pub struct SafeUserActions {
    log: std::sync::Arc<ActionLogStore>,
}

impl SafeUserActions {
    const PROTECTED: [&'static str; 24] = [
        "explorer", "shellexperiencehost", "searchhost", "startmenuexperiencehost",
        "applicationframehost", "systemsettings", "textinputhost", "gamebar",
        "gamingservices", "gamingservicesnet", "securityhealthsystray", "gametune",
        "dwm", "sihost", "ctfmon", "runtimebroker", "lockapp", "taskmgr",
        "csrss", "lsass", "services", "svchost", "winlogon", "msmpeng",
    ];

    pub fn new(log: std::sync::Arc<ActionLogStore>) -> Self {
        Self { log }
    }

    pub fn close_window_gracefully(&self, app: &BackgroundApp) -> Result<String, String> {
        if app.process_id == 0 || app.hwnd == 0 {
            return Err("Process window handle is unavailable. Refresh first.".into());
        }
        if Self::PROTECTED
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&app.process_name))
        {
            return Err("GameTune will not close system or security processes.".into());
        }
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "CloseWindow".into(),
            summary: format!("Asked {} ({}) to close", app.process_name, app.window_title),
            target: Some(format!("{} (PID {})", app.process_name, app.process_id)),
            before_state: Some(format!("{}|{}", app.process_name, app.process_id)),
            after_state: None,
            result: "Pending".into(),
            rollback_available: false,
            detail: "Sent WM_CLOSE without force-killing.".into(),
        };
        self.log.append(&record)?;
        let sent = unsafe { PostMessageW(app.hwnd as HWND, WM_CLOSE, 0, 0) } != 0;
        if sent {
            record.result = "Succeeded".into();
            record.detail = "Sent a graceful close request (WM_CLOSE).".into();
            self.log.update(&record)?;
            Ok(record.detail)
        } else {
            let os_err = std::io::Error::last_os_error();
            let err = format!("The window did not accept WM_CLOSE: {os_err}");
            record.result = "Failed".into();
            record.detail = err.clone();
            Err(update_with_err(&self.log, &record, err))
        }
    }

    pub fn flush_dns_cache(&self) -> Result<String, String> {
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "FlushDns".into(),
            summary: "Flush Windows DNS resolver cache".into(),
            target: Some("ipconfig.exe /flushdns".into()),
            before_state: None,
            after_state: None,
            result: "Pending".into(),
            rollback_available: false,
            detail: "Running ipconfig.exe /flushdns.".into(),
        };
        self.log.append(&record)?;
        let out = match Command::new("ipconfig.exe")
            .arg("/flushdns")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            Ok(o) => o,
            Err(e) => {
                let err = format!("Could not start ipconfig.exe: {e}");
                record.result = "Failed".into();
                record.detail = err.clone();
                return Err(update_with_err(&self.log, &record, err));
            }
        };
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let msg = if err.is_empty() {
                format!("ipconfig.exe /flushdns exited with code {:?}.", out.status.code())
            } else {
                err
            };
            record.result = "Failed".into();
            record.detail = msg.clone();
            return Err(update_with_err(&self.log, &record, msg));
        }
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        record.result = "Succeeded".into();
        record.detail = if stdout.is_empty() {
            "DNS resolver cache flushed.".into()
        } else {
            stdout
        };
        self.log.update(&record)?;
        Ok(record.detail)
    }

    pub fn open_task_manager(&self) -> Result<(), String> {
        let op = to_wide("open");
        let file = to_wide("taskmgr.exe");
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
            return Err(format!(
                "Could not open Task Manager (code {}): {}",
                res as isize,
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub fn open_recycle_bin(&self) -> Result<(), String> {
        Command::new("explorer.exe")
            .arg("shell:RecycleBinFolder")
            .spawn()
            .map_err(|e| format!("Could not open Recycle Bin: {e}"))?;
        Ok(())
    }
}

pub struct SafeOptimizer {
    tweaks: WindowsTweaksClient,
    advanced: AdvancedTweaksClient,
    ram: RamOptimizer,
    power: SafePowerPlans,
    user_actions: SafeUserActions,
    debloat: DebloatClient,
    startup: StartupProbe,
    log: std::sync::Arc<ActionLogStore>,
}

impl SafeOptimizer {
    pub fn new(log: std::sync::Arc<ActionLogStore>) -> Self {
        Self {
            tweaks: WindowsTweaksClient::new(),
            advanced: AdvancedTweaksClient::new(),
            ram: RamOptimizer,
            power: SafePowerPlans::new(log.clone()),
            user_actions: SafeUserActions::new(log.clone()),
            debloat: DebloatClient,
            startup: StartupProbe,
            log,
        }
    }

    pub fn read_tweaks(&self) -> Vec<TweakState> {
        self.tweaks.read_all()
    }

    pub fn read_advanced_tweaks(&self) -> Vec<TweakState> {
        self.advanced.read_all()
    }

    pub fn saved_quick_backup_count(&self) -> usize {
        self.tweaks.saved_backup_count()
    }

    pub fn saved_advanced_backup_count(&self) -> usize {
        self.advanced.saved_backup_count()
    }

    pub fn apply_tweak(&self, id: &str) -> Result<String, String> {
        let target = WindowsTweaksClient::target_path_for(id).to_string();
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "ApplyTweak".into(),
            summary: format!("Apply optimization {id}"),
            target: Some(target),
            before_state: Some(id.into()),
            after_state: None,
            result: "Pending".into(),
            rollback_available: false,
            detail: String::new(),
        };
        self.log.append(&record)?;
        match self.tweaks.apply(id) {
            Ok(detail) => {
                record.result = "Succeeded".into();
                record.rollback_available = true;
                record.detail = detail.clone();
                self.log.update(&record)?;
                Ok(detail)
            }
            Err(err) => {
                record.result = "Failed".into();
                record.detail = err.clone();
                Err(update_with_err(&self.log, &record, err))
            }
        }
    }

    pub fn revert_tweak(&self, id: &str) -> Result<String, String> {
        let target = WindowsTweaksClient::target_path_for(id).to_string();
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "RevertTweak".into(),
            summary: format!("Revert optimization {id}"),
            target: Some(target),
            before_state: None,
            after_state: None,
            result: "Pending".into(),
            rollback_available: false,
            detail: String::new(),
        };
        self.log.append(&record)?;
        match self.tweaks.revert(id) {
            Ok(detail) => {
                record.result = "Succeeded".into();
                record.detail = detail.clone();
                self.log.update(&record)?;
                Ok(detail)
            }
            Err(err) => {
                record.result = "Failed".into();
                record.detail = err.clone();
                Err(update_with_err(&self.log, &record, err))
            }
        }
    }

    pub fn apply_advanced_tweak(&self, id: &str) -> Result<String, String> {
        let spec = AdvancedTweakCatalog::find(id)
            .ok_or_else(|| "Unknown advanced optimization.".to_string())?;
        let target = AdvancedTweaksClient::target_path_for(spec);
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "ApplyAdvancedTweak".into(),
            summary: spec.name.into(),
            target: Some(target),
            before_state: Some(id.into()),
            after_state: None,
            result: "Pending".into(),
            rollback_available: false,
            detail: String::new(),
        };
        self.log.append(&record)?;
        match self.advanced.apply(id) {
            Ok(detail) => {
                record.result = "Succeeded".into();
                record.rollback_available = true;
                record.detail = format!("{detail} (Disables: {})", spec.disables);
                self.log.update(&record)?;
                Ok(detail)
            }
            Err(err) => {
                record.result = "Failed".into();
                record.detail = err.clone();
                Err(update_with_err(&self.log, &record, err))
            }
        }
    }

    pub fn revert_advanced_tweak(&self, id: &str) -> Result<String, String> {
        let spec = AdvancedTweakCatalog::find(id)
            .ok_or_else(|| "Unknown advanced optimization.".to_string())?;
        let target = AdvancedTweaksClient::target_path_for(spec);
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "RevertAdvancedTweak".into(),
            summary: format!("Restore {}", spec.name),
            target: Some(target),
            before_state: None,
            after_state: None,
            result: "Pending".into(),
            rollback_available: false,
            detail: String::new(),
        };
        self.log.append(&record)?;
        match self.advanced.revert(id) {
            Ok(detail) => {
                record.result = "Succeeded".into();
                record.detail = detail.clone();
                self.log.update(&record)?;
                Ok(detail)
            }
            Err(err) => {
                record.result = "Failed".into();
                record.detail = err.clone();
                Err(update_with_err(&self.log, &record, err))
            }
        }
    }

    pub fn revert_all_tweaks(&self) -> Result<String, String> {
        let current = self.tweaks.read_all();
        let mut reverted = 0usize;
        let mut warnings = Vec::new();
        for t in current {
            if t.can_revert {
                self.tweaks.revert(t.id)?;
                reverted += 1;
            }
        }
        let mut power_note = String::new();
        match self.power.load() {
            Ok(ov) => {
                if ov.can_restore {
                    match self.power.restore() {
                        Ok(_) => power_note = " Restored previous power plan.".into(),
                        Err(e) => warnings.push(format!("Power plan restore failed: {e}")),
                    }
                }
            }
            Err(e) => warnings.push(format!("Power plan check failed: {e}")),
        }
        let mut summary = if reverted == 0 && power_note.is_empty() {
            "No saved GameTune standard tweaks needed reverting.".into()
        } else {
            format!("Restored {reverted} Windows tweak(s).{power_note}")
        };
        if !warnings.is_empty() {
            summary.push_str(&format!(" Warnings: {}", warnings.join("; ")));
        }
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "RevertAllTweaks".into(),
            summary: "Restore all saved GameTune optimizations".into(),
            target: Some("HKCU tweak backups + powercfg".into()),
            before_state: None,
            after_state: None,
            result: if warnings.is_empty() { "Succeeded".into() } else { "Partial".into() },
            rollback_available: false,
            detail: summary.clone(),
        };
        append_checked(&self.log, &record, &mut warnings);
        if !warnings.is_empty() && !summary.contains("Warnings:") {
            summary.push_str(&format!(" Warnings: {}", warnings.join("; ")));
            record.detail = summary.clone();
        }
        Ok(summary)
    }

    pub fn trim_ram(&self) -> RamTrimResult {
        let mut res = self.ram.trim_working_sets();
        let mut warnings = Vec::new();
        append_checked(
            &self.log,
            &ActionRecord {
                id: new_id(),
                utc: now_utc(),
                category: "TrimRam".into(),
                summary: "Trim unused process working sets".into(),
                target: Some("K32EmptyWorkingSet (user session processes)".into()),
                before_state: Some(format!("{} free", format_bytes(res.before.available_bytes))),
                after_state: Some(format!("{} free", format_bytes(res.after.available_bytes))),
                result: "Succeeded".into(),
                rollback_available: false,
                detail: res.summary.clone(),
            },
            &mut warnings,
        );
        if !warnings.is_empty() {
            res.summary.push_str(&format!(" ({})", warnings.join("; ")));
        }
        res
    }

    pub fn run_auto_optimize(
        &self,
        include_power: bool,
        include_ram: bool,
        include_dns: bool,
    ) -> Result<AutoOptimizeSummary, String> {
        let mut applied = 0usize;
        let mut warnings = Vec::new();
        for t in self.tweaks.read_all() {
            if !t.is_optimized {
                self.tweaks.apply(t.id)?;
                applied += 1;
            }
        }
        let mut power_note = "Power plan unchanged.".to_string();
        if include_power {
            match self.power.load() {
                Ok(ov) => {
                    if BuiltInPowerPlans::is_aggressive(&ov.active_guid)
                        || !BuiltInPowerPlans::is_built_in(&ov.active_guid)
                    {
                        power_note = format!("Kept active plan ({}).", ov.active_name);
                    } else if let Some(target) = ov
                        .plans
                        .iter()
                        .find(|p| {
                            p.can_apply
                                && p.guid
                                    .eq_ignore_ascii_case(BuiltInPowerPlans::HIGH_PERFORMANCE)
                        })
                        .or_else(|| {
                            ov.plans.iter().find(|p| {
                                p.can_apply
                                    && p.guid
                                        .eq_ignore_ascii_case(BuiltInPowerPlans::ULTIMATE_PERFORMANCE)
                            })
                        })
                    {
                        match self.power.switch(&target.guid) {
                            Ok(_) => power_note = format!("Switched power plan to {}.", target.name),
                            Err(e) => {
                                power_note = format!("Power plan switch failed: {e}");
                                warnings.push(format!("Power plan: {e}"));
                            }
                        }
                    } else if ov.has_battery != Some(false) {
                        power_note = "Kept power plan (laptop/battery safety policy).".into();
                    }
                }
                Err(e) => {
                    power_note = format!("Power plan query failed: {e}");
                    warnings.push(format!("Power plan query: {e}"));
                }
            }
        }
        let freed = if include_ram {
            self.ram.trim_working_sets().freed_bytes
        } else {
            0
        };
        let dns_flushed = if include_dns {
            match self.user_actions.flush_dns_cache() {
                Ok(_) => true,
                Err(e) => {
                    warnings.push(format!("DNS flush: {e}"));
                    false
                }
            }
        } else {
            false
        };
        let mut detail = format!(
            "Applied {applied} HKCU tweak(s), trimmed {} RAM, {}{power_note}",
            format_bytes(freed),
            if dns_flushed { "flushed DNS, " } else { "" }
        );
        if !warnings.is_empty() {
            detail.push_str(&format!(" | Warnings: {}", warnings.join("; ")));
        }
        append_checked(
            &self.log,
            &ActionRecord {
                id: new_id(),
                utc: now_utc(),
                category: "AutoOptimize".into(),
                summary: "Run Competitive Preset (HKCU + RAM/Power/DNS)".into(),
                target: Some("HKCU Windows tweaks + powercfg + RAM + ipconfig".into()),
                before_state: None,
                after_state: None,
                result: if warnings.is_empty() { "Succeeded".into() } else { "Partial".into() },
                rollback_available: true,
                detail: detail.clone(),
            },
            &mut warnings,
        );
        Ok(AutoOptimizeSummary {
            tweaks_applied: applied,
            ram_freed_bytes: freed,
            dns_flushed,
            power_note,
            warnings,
            detail,
        })
    }

    pub fn run_balanced_preset(
        &self,
        include_ram: bool,
        include_dns: bool,
    ) -> Result<AutoOptimizeSummary, String> {
        let mut applied = 0usize;
        let mut warnings = Vec::new();
        for t in self.tweaks.read_all() {
            if t.is_balanced_safe && !t.is_optimized {
                self.tweaks.apply(t.id)?;
                applied += 1;
            }
        }
        let freed = if include_ram {
            self.ram.trim_working_sets().freed_bytes
        } else {
            0
        };
        let dns_flushed = if include_dns {
            match self.user_actions.flush_dns_cache() {
                Ok(_) => true,
                Err(e) => {
                    warnings.push(format!("DNS flush: {e}"));
                    false
                }
            }
        } else {
            false
        };
        let mut detail = format!(
            "Balanced Preset: applied {applied} gaming/input tweak(s), trimmed {} RAM{}",
            format_bytes(freed),
            if dns_flushed { ", flushed DNS." } else { "." }
        );
        if !warnings.is_empty() {
            detail.push_str(&format!(" | Warnings: {}", warnings.join("; ")));
        }
        append_checked(
            &self.log,
            &ActionRecord {
                id: new_id(),
                utc: now_utc(),
                category: "BalancedPreset".into(),
                summary: "Run Balanced Preset (HKCU gaming/input)".into(),
                target: Some("HKCU safe gaming/input tweaks".into()),
                before_state: None,
                after_state: None,
                result: if warnings.is_empty() { "Succeeded".into() } else { "Partial".into() },
                rollback_available: true,
                detail: detail.clone(),
            },
            &mut warnings,
        );
        Ok(AutoOptimizeSummary {
            tweaks_applied: applied,
            ram_freed_bytes: freed,
            dns_flushed,
            power_note: "Visuals & power kept as-is.".into(),
            warnings,
            detail,
        })
    }

    pub fn set_high_performance_gpu(&self, exe_path: &str) -> Result<String, String> {
        self.tweaks.set_high_performance_gpu(exe_path)?;
        let fname = Path::new(exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe_path);
        let mut warnings = Vec::new();
        append_checked(
            &self.log,
            &ActionRecord {
                id: new_id(),
                utc: now_utc(),
                category: "GpuPreference".into(),
                summary: format!("Set High Performance GPU for {fname}"),
                target: Some(format!(r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences\{exe_path}")),
                before_state: None,
                after_state: Some(exe_path.into()),
                result: "Succeeded".into(),
                rollback_available: true,
                detail: "Verified GpuPreference=2;".into(),
            },
            &mut warnings,
        );
        let mut msg = format!("Set High Performance GPU for {fname}.");
        if !warnings.is_empty() {
            msg.push_str(&format!(" ({})", warnings.join("; ")));
        }
        Ok(msg)
    }

    pub fn remove_gpu_preference(&self, exe_path: &str) -> Result<String, String> {
        let fname = Path::new(exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe_path);
        let mut record = ActionRecord {
            id: new_id(),
            utc: now_utc(),
            category: "GpuPreference".into(),
            summary: format!("Remove GPU preference for {fname}"),
            target: Some(format!(r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences\{exe_path}")),
            before_state: Some(exe_path.into()),
            after_state: None,
            result: "Pending".into(),
            rollback_available: false,
            detail: String::new(),
        };
        self.log.append(&record)?;
        match self.tweaks.remove_gpu_preference(exe_path) {
            Ok(()) => {
                record.result = "Succeeded".into();
                record.detail = "Removed registry value and verified absence.".into();
                self.log.update(&record)?;
                Ok(format!("Removed GPU preference for {fname}."))
            }
            Err(err) => {
                record.result = "Failed".into();
                record.detail = err.clone();
                Err(update_with_err(&self.log, &record, err))
            }
        }
    }

    pub fn toggle_game_fullscreen_opt(
        &self,
        exe_path: &str,
        disable: bool,
    ) -> Result<String, String> {
        self.tweaks
            .set_disable_fullscreen_optimizations(exe_path, disable)?;
        let fname = Path::new(exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe_path);
        let msg = format!(
            "{} Fullscreen Optimizations for {fname}.",
            if disable { "Disabled" } else { "Restored" }
        );
        let mut warnings = Vec::new();
        append_checked(
            &self.log,
            &ActionRecord {
                id: new_id(),
                utc: now_utc(),
                category: "GameCompat".into(),
                summary: msg.clone(),
                target: Some(format!(r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers\{exe_path}")),
                before_state: None,
                after_state: None,
                result: "Succeeded".into(),
                rollback_available: true,
                detail: msg.clone(),
            },
            &mut warnings,
        );
        Ok(msg)
    }

    pub fn boost_and_launch_game(&self, exe_path: &str) -> Result<String, String> {
        let p = Path::new(exe_path);
        if !p.exists() {
            return Err(format!("Game executable no longer exists at {exe_path}"));
        }
        let ram = self.ram.trim_working_sets();
        let mut cmd = Command::new(p);
        if let Some(dir) = p.parent() {
            cmd.current_dir(dir);
        }
        cmd.spawn()
            .map_err(|e| format!("Could not launch game: {e}"))?;
        let fname = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe_path);
        let mut msg = format!(
            "Cleared {} RAM and launched {fname}.",
            format_bytes(ram.freed_bytes)
        );
        let mut warnings = Vec::new();
        append_checked(
            &self.log,
            &ActionRecord {
                id: new_id(),
                utc: now_utc(),
                category: "BoostLaunch".into(),
                summary: format!("Boost & launch {fname}"),
                target: Some(exe_path.into()),
                before_state: None,
                after_state: None,
                result: "Succeeded".into(),
                rollback_available: false,
                detail: msg.clone(),
            },
            &mut warnings,
        );
        if !warnings.is_empty() {
            msg.push_str(&format!(" ({})", warnings.join("; ")));
        }
        Ok(msg)
    }

    pub fn set_startup_enabled(
        &self,
        entry: &StartupEntry,
        enable: bool,
    ) -> Result<String, String> {
        self.startup.set_user_startup_enabled(&entry.name, enable)?;
        let summary = format!(
            "{} startup entry {}",
            if enable { "Enabled" } else { "Disabled" },
            entry.name
        );
        let mut warnings = Vec::new();
        append_checked(
            &self.log,
            &ActionRecord {
                id: new_id(),
                utc: now_utc(),
                category: "StartupToggle".into(),
                summary: summary.clone(),
                target: Some(format!(r"HKCU\...\StartupApproved\Run\{}", entry.name)),
                before_state: None,
                after_state: Some(if enable { "Enabled".into() } else { "Disabled".into() }),
                result: "Succeeded".into(),
                rollback_available: true,
                detail: "Verified StartupApproved\\Run binary state.".into(),
            },
            &mut warnings,
        );
        let mut out = format!("{summary}.");
        if !warnings.is_empty() {
            out.push_str(&format!(" ({})", warnings.join("; ")));
        }
        Ok(out)
    }

    pub fn remove_bloat_apps(&self, candidates: &[BloatAppCandidate]) -> (usize, Vec<String>) {
        let mut removed = 0usize;
        let mut errors = Vec::new();
        for item in candidates {
            match self.debloat.remove_package(item) {
                Ok(()) => {
                    removed += 1;
                    append_checked(
                        &self.log,
                        &ActionRecord {
                            id: new_id(),
                            utc: now_utc(),
                            category: "Debloat".into(),
                            summary: format!("Removed optional Store app {}", item.display_name),
                            target: Some(item.full_name.clone()),
                            before_state: Some(item.full_name.clone()),
                            after_state: None,
                            result: "Succeeded".into(),
                            rollback_available: false,
                            detail: "Remove-AppxPackage completed.".into(),
                        },
                        &mut errors,
                    );
                }
                Err(e) => {
                    let msg = format!("{}: {e}", item.display_name);
                    append_checked(
                        &self.log,
                        &ActionRecord {
                            id: new_id(),
                            utc: now_utc(),
                            category: "Debloat".into(),
                            summary: format!("Failed removing {}", item.display_name),
                            target: Some(item.full_name.clone()),
                            before_state: Some(item.full_name.clone()),
                            after_state: None,
                            result: "Failed".into(),
                            rollback_available: false,
                            detail: e.clone(),
                        },
                        &mut errors,
                    );
                    errors.push(msg);
                }
            }
        }
        (removed, errors)
    }
}
