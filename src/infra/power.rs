use crate::domain::{is_valid_guid_text, BuiltInPowerPlans, PowerPlanInfo};
use crate::infra::CREATE_NO_WINDOW;
use std::os::windows::process::CommandExt;
use std::process::Command;

pub struct PowerCfgClient;

impl PowerCfgClient {
    pub fn list(&self) -> Result<Vec<PowerPlanInfo>, String> {
        let output = Self::run(&["/list"])?;
        let mut plans = Vec::new();
        for line in output.lines() {
            if let Some((guid, name, active)) = Self::parse_plan_line(line) {
                plans.push(PowerPlanInfo {
                    guid,
                    name,
                    is_active: active,
                });
            }
        }
        if plans.is_empty() {
            return Err("powercfg did not return any power plans.".into());
        }
        if plans.iter().filter(|p| p.is_active).count() != 1 {
            let active = self.read_active_guid()?;
            for p in &mut plans {
                p.is_active = p.guid.eq_ignore_ascii_case(&active);
            }
        }
        Ok(plans)
    }

    pub fn read_active_guid(&self) -> Result<String, String> {
        let output = Self::run(&["/getactivescheme"])?;
        Self::parse_plan_line(&output)
            .map(|(g, _, _)| g)
            .ok_or_else(|| "powercfg did not report an active power plan.".into())
    }

    pub fn set_active(&self, guid: &str) -> Result<(), String> {
        self.set_scheme_internal(guid, false)
    }

    pub fn restore_saved_scheme(&self, guid: &str) -> Result<(), String> {
        self.set_scheme_internal(guid, true)
    }

    fn set_scheme_internal(&self, guid: &str, allow_non_built_in: bool) -> Result<(), String> {
        let canonical = guid.trim().to_lowercase();
        if !is_valid_guid_text(&canonical) {
            return Err("The power plan id is not valid.".into());
        }
        let plans = self.list()?;
        if !plans.iter().any(|p| p.guid.eq_ignore_ascii_case(&canonical)) {
            return Err("That power plan is not on this PC.".into());
        }
        if !allow_non_built_in && !BuiltInPowerPlans::is_built_in(&canonical) {
            return Err("GameTune only switches built-in Windows power plans.".into());
        }
        Self::run(&["/setactive", &canonical])?;
        let now = self.read_active_guid()?;
        if !now.eq_ignore_ascii_case(&canonical) {
            return Err("Windows did not activate that power plan.".into());
        }
        Ok(())
    }

    fn parse_plan_line(line: &str) -> Option<(String, String, bool)> {
        let trimmed = line.trim();
        let active = trimmed.ends_with('*');
        let bytes = trimmed.as_bytes();
        if bytes.len() < 36 {
            return None;
        }
        for start in 0..=bytes.len() - 36 {
            let candidate = &trimmed[start..start + 36];
            if is_valid_guid_text(candidate) {
                let rest = &trimmed[start + 36..];
                let open = rest.find('(')?;
                let close = rest.rfind(')')?;
                if close > open {
                    let name = rest[open + 1..close].trim().to_string();
                    return Some((candidate.to_lowercase(), name, active));
                }
            }
        }
        None
    }

    fn run(args: &[&str]) -> Result<String, String> {
        let out = Command::new("powercfg.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Could not start powercfg.exe: {e}"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                "powercfg.exe failed.".into()
            } else {
                stderr
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}
