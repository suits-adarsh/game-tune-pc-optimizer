use crate::domain::{ActionRecord, UserSettings};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

pub fn gametune_data_dir_checked() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("GameTune");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create GameTune data directory '{}': {e}", dir.display()))?;
    Ok(dir)
}

pub fn gametune_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("GameTune")
}

pub struct ActionLogStore {
    gate: Mutex<()>,
    dir_path: PathBuf,
    path: PathBuf,
}

impl ActionLogStore {
    pub fn new() -> Self {
        let dir_path = gametune_data_dir();
        let path = dir_path.join("actions.json");
        Self {
            gate: Mutex::new(()),
            dir_path,
            path,
        }
    }

    pub fn directory_path(&self) -> &PathBuf {
        &self.dir_path
    }

    pub fn read_all(&self) -> Result<Vec<ActionRecord>, String> {
        let _guard = self.gate.lock().map_err(|e| e.to_string())?;
        self.load_unlocked()
    }

    pub fn append(&self, record: &ActionRecord) -> Result<(), String> {
        let _guard = self.gate.lock().map_err(|e| e.to_string())?;
        let mut all = self.load_unlocked()?;
        all.push(record.clone());
        self.save_unlocked(&all)
    }

    pub fn update(&self, record: &ActionRecord) -> Result<(), String> {
        let _guard = self.gate.lock().map_err(|e| e.to_string())?;
        let mut all = self.load_unlocked()?;
        let Some(pos) = all.iter().position(|r| r.id == record.id) else {
            return Err("The action log entry could not be updated, so the result was not recorded as successful.".into());
        };
        all[pos] = record.clone();
        self.save_unlocked(&all)
    }

    fn load_unlocked(&self) -> Result<Vec<ActionRecord>, String> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(&self.path).map_err(|e| e.to_string())?;
        if text.trim().is_empty() {
            return Ok(Vec::new());
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    fn save_unlocked(&self, records: &[ActionRecord]) -> Result<(), String> {
        fs::create_dir_all(&self.dir_path).map_err(|e| {
            format!(
                "Could not prepare log directory '{}': {e}",
                self.dir_path.display()
            )
        })?;
        let tmp = self.dir_path.join("actions.json.tmp");
        let data = serde_json::to_string_pretty(records).map_err(|e| e.to_string())?;
        fs::write(&tmp, data).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

impl Default for ActionLogStore {
    fn default() -> Self {
        Self::new()
    }
}

pub struct UserSettingsStore {
    path: PathBuf,
}

impl UserSettingsStore {
    pub fn new() -> Self {
        let dir = gametune_data_dir();
        Self {
            path: dir.join("settings.json"),
        }
    }

    pub fn load_checked(&self) -> Result<UserSettings, String> {
        if !self.path.exists() {
            return Ok(UserSettings::default());
        }
        let text = fs::read_to_string(&self.path)
            .map_err(|e| format!("Could not read settings '{}': {e}", self.path.display()))?;
        if text.trim().is_empty() {
            return Ok(UserSettings::default());
        }
        serde_json::from_str(&text)
            .map_err(|e| format!("Settings file '{}' is invalid JSON: {e}", self.path.display()))
    }

    pub fn load(&self) -> UserSettings {
        self.load_checked().unwrap_or_default()
    }

    pub fn save(&self, settings: &UserSettings) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Could not prepare settings directory '{}': {e}",
                    parent.display()
                )
            })?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
        fs::write(&tmp, data).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

impl Default for UserSettingsStore {
    fn default() -> Self {
        Self::new()
    }
}
