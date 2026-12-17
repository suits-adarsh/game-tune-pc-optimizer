use crate::domain::{
    classify_temp_file, format_shfileop_code, RecycleBinPolicyEvaluator, TempCandidateStatus,
    TempCleanupAggregator, TempDeleteResult, TempFileEntry, TempPathGuard, TempPathRules,
    TempPlan, VolumeRecycleSetting,
};
use crate::infra::to_wide;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Storage::FileSystem::{
    GetVolumeNameForVolumeMountPointW, FILE_ATTRIBUTE_REPARSE_POINT,
};
use windows_sys::Win32::UI::Shell::{
    SHFileOperationW, SHQueryRecycleBinW, FOF_ALLOWUNDO, FOF_FILESONLY, FOF_NOCONFIRMATION,
    FOF_NOCONFIRMMKDIR, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW, SHQUERYRBINFO,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

pub struct RecycleBinPolicy;

impl RecycleBinPolicy {
    pub fn ensure_undo_is_possible(target_path: Option<&Path>) -> Result<(), String> {
        let policy_cu = Self::policy_disables(HKEY_CURRENT_USER);
        let policy_lm = Self::policy_disables(HKEY_LOCAL_MACHINE);

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let mut root_nuke: Option<u32> = None;
        let mut volumes = Vec::new();
        if let Ok(bucket) =
            hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket")
        {
            if let Ok(n) = bucket.get_value::<u32, _>("NukeOnDelete") {
                root_nuke = Some(n);
            }
            if let Ok(vol_root) = bucket.open_subkey("Volume") {
                for sub_name in vol_root.enum_keys().flatten() {
                    if let Ok(vol_key) = vol_root.open_subkey(&sub_name) {
                        let nuke = vol_key.get_value::<u32, _>("NukeOnDelete").ok();
                        let max_cap = vol_key.get_value::<u32, _>("MaxCapacity").ok();
                        volumes.push(VolumeRecycleSetting {
                            volume_key: sub_name,
                            nuke_on_delete: nuke,
                            max_capacity: max_cap,
                        });
                    }
                }
            }
        }

        let target_vol = target_path.and_then(Self::try_get_volume_guid);
        if let Some(reason) = RecycleBinPolicyEvaluator::get_blocking_reason(
            policy_cu,
            policy_lm,
            root_nuke,
            &volumes,
            target_vol.as_deref(),
        ) {
            return Err(reason.into());
        }
        Ok(())
    }

    fn policy_disables(hive: winreg::HKEY) -> bool {
        let key = RegKey::predef(hive);
        if let Ok(pol) =
            key.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer")
        {
            if let Ok(val) = pol.get_value::<u32, _>("NoRecycleBin") {
                return val == 1;
            }
        }
        false
    }

    fn try_get_volume_guid(path: &Path) -> Option<String> {
        let mut comps = path.components();
        let prefix = match comps.next()? {
            std::path::Component::Prefix(p) => p.as_os_str().to_string_lossy().into_owned(),
            _ => return None,
        };
        let mount = if prefix.ends_with('\\') {
            prefix
        } else {
            format!("{prefix}\\")
        };
        let wide_mount = to_wide(&mount);
        let mut buf = [0u16; 64];
        let ok = unsafe {
            GetVolumeNameForVolumeMountPointW(
                wide_mount.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        };
        if ok == 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let vol_str = String::from_utf16_lossy(&buf[..end]);
        let open = vol_str.find('{')?;
        let close = vol_str.find('}')?;
        if close > open {
            Some(vol_str[open..=close].to_string())
        } else {
            None
        }
    }
}

pub struct TempCleanupIo;

impl TempCleanupIo {
    pub const FILE_CAP: usize = 20_000;

    pub fn query_recycle_bin_usage() -> (u64, u64) {
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            i64Size: 0,
            i64NumItems: 0,
        };
        let hr = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) };
        if hr == 0 {
            (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64)
        } else {
            (0, 0)
        }
    }

    pub fn scan(&self) -> Result<TempPlan, String> {
        let root_path = std::env::temp_dir();
        let cutoff = SystemTime::now() - Duration::from_secs(3600);
        Self::scan_dir_with_cutoff(&root_path, cutoff)
    }

    pub fn scan_dir_with_cutoff(
        root_path: &Path,
        cutoff: SystemTime,
    ) -> Result<TempPlan, String> {
        let root_str = root_path.to_string_lossy().into_owned();
        if !root_path.exists() {
            return Ok(TempPlan {
                root: root_str,
                files: Vec::new(),
                entries: Vec::new(),
                bytes: 0,
                skipped_recent: 0,
                skipped_protected: 0,
                skipped_unreadable: 0,
                hit_file_cap: false,
            });
        }
        if !TempPathGuard::is_under_root(root_path, root_path) {
            return Err("The Temp folder path is not usable.".into());
        }

        let mut entries = Vec::new();
        let mut bytes = 0u64;
        let mut skipped_recent = 0usize;
        let mut skipped_protected = 0usize;
        let mut skipped_unreadable = 0usize;
        let mut hit_cap = false;

        let mut stack = vec![root_path.to_path_buf()];
        while let Some(dir) = stack.pop() {
            if !TempPathGuard::is_under_root(root_path, &dir)
                || Self::chain_has_reparse(root_path, &dir)
            {
                skipped_protected += 1;
                continue;
            }
            let Ok(read_dir) = fs::read_dir(&dir) else {
                skipped_unreadable += 1;
                continue;
            };
            for item in read_dir {
                if entries.len() >= Self::FILE_CAP {
                    hit_cap = true;
                    stack.clear();
                    break;
                }
                let Ok(entry) = item else {
                    skipped_unreadable += 1;
                    continue;
                };
                let p = entry.path();
                let Ok(meta) = fs::symlink_metadata(&p) else {
                    skipped_unreadable += 1;
                    continue;
                };
                let is_reparse = (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
                if is_reparse {
                    skipped_protected += 1;
                    continue;
                }
                if meta.is_dir() {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if TempPathRules::is_blocked_directory(name) {
                        skipped_protected += 1;
                        continue;
                    }
                    stack.push(p);
                    continue;
                }
                match classify_temp_file(
                    meta.is_dir(),
                    is_reparse,
                    meta.modified().ok(),
                    cutoff,
                    meta.len(),
                ) {
                    TempCandidateStatus::Ready(len) => {
                        entries.push(TempFileEntry {
                            full_path: p.to_string_lossy().into_owned(),
                            bytes: len,
                        });
                        bytes = bytes.saturating_add(len);
                    }
                    TempCandidateStatus::Recent => skipped_recent += 1,
                    TempCandidateStatus::Protected => skipped_protected += 1,
                    TempCandidateStatus::Unreadable => skipped_unreadable += 1,
                }
            }
        }

        entries.sort_by_key(|a| std::cmp::Reverse(a.bytes));
        let files = entries.iter().map(|e| e.full_path.clone()).collect();
        Ok(TempPlan {
            root: root_str,
            files,
            entries,
            bytes,
            skipped_recent,
            skipped_protected,
            skipped_unreadable,
            hit_file_cap: hit_cap,
        })
    }

    pub fn delete_to_recycle_bin(&self, plan: &TempPlan) -> Result<TempDeleteResult, String> {
        let root = std::env::temp_dir();
        RecycleBinPolicy::ensure_undo_is_possible(Some(&root))?;

        let plan_root = PathBuf::from(&plan.root);
        if !TempPathGuard::is_under_root(&root, &root)
            || !root
                .to_string_lossy()
                .eq_ignore_ascii_case(&plan_root.to_string_lossy())
        {
            return Err("The cleanup preview is not for the current Temp folder. Scan again.".into());
        }

        let mut accepted: Vec<(String, u64)> = Vec::new();
        let mut skipped_count = 0usize;
        let mut failed_count = 0usize;
        let mut errors = Vec::new();

        for file in &plan.files {
            let p = PathBuf::from(file);
            let meta = match fs::symlink_metadata(&p) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    skipped_count += 1;
                    continue;
                }
                Err(e) => {
                    failed_count += 1;
                    errors.push(format!("{file}: unreadable metadata ({e})"));
                    continue;
                }
            };
            if meta.is_dir() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                skipped_count += 1;
                continue;
            }
            if !TempPathGuard::is_under_root(&root, &p)
                || Self::chain_has_reparse(&root, &p)
                || TempPathGuard::has_blocked_or_parent_segment(&root, &p)
            {
                skipped_count += 1;
                continue;
            }
            accepted.push((file.clone(), meta.len()));
        }

        let mut moved_count = 0usize;
        let mut bytes_reclaimed = 0u64;

        for (file, size) in accepted {
            let (code, aborted) = Self::sh_recycle_single(&file);
            let still_exists = Path::new(&file).exists();

            if code == 0 && !aborted && !still_exists {
                moved_count += 1;
                bytes_reclaimed = bytes_reclaimed.saturating_add(size);
            } else if !still_exists && code == 2 {
                // Disappeared concurrently before SHFileOperationW executed.
                skipped_count += 1;
            } else {
                failed_count += 1;
                let reason = if still_exists {
                    match OpenOptions::new().write(true).open(&file) {
                        Err(io_err) => format!(
                            "{} [code={} (0x{:X}), aborted={aborted}, OS: {io_err}]",
                            format_shfileop_code(code),
                            code,
                            code
                        ),
                        Ok(_) if aborted => {
                            format!("SHFileOperationW aborted for file [code={code} (0x{code:X})]")
                        }
                        Ok(_) if code != 0 => format!(
                            "{} [code={code} (0x{code:X})]",
                            format_shfileop_code(code)
                        ),
                        Ok(_) => "File still exists at original location after SHFileOperationW returned 0".to_string(),
                    }
                } else {
                    format!(
                        "Post-delete shell status abnormal (code={code} / 0x{code:X}, aborted={aborted})"
                    )
                };
                errors.push(format!("{file}: {reason}"));
            }
        }

        Ok(TempCleanupAggregator::summarize(
            moved_count,
            skipped_count,
            failed_count,
            bytes_reclaimed,
            errors,
        ))
    }

    fn chain_has_reparse(root: &Path, path: &Path) -> bool {
        let is_non_dir = fs::symlink_metadata(path)
            .map(|m| !m.is_dir())
            .unwrap_or(false);
        let mut current = if is_non_dir {
            path.parent().map(Path::to_path_buf)
        } else {
            Some(path.to_path_buf())
        };
        while let Some(cur) = current {
            if !TempPathGuard::is_under_root(root, &cur) {
                break;
            }
            match fs::symlink_metadata(&cur) {
                Ok(m) => {
                    if (m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                        return true;
                    }
                }
                Err(_) => return true,
            }
            if cur
                .to_string_lossy()
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(root.to_string_lossy().trim_end_matches('\\'))
            {
                break;
            }
            current = cur.parent().map(Path::to_path_buf);
        }
        false
    }

    fn sh_recycle_single(file: &str) -> (i32, bool) {
        let mut wide: Vec<u16> = file.encode_utf16().collect();
        wide.push(0);
        wide.push(0);
        let mut op = SHFILEOPSTRUCTW {
            hwnd: std::ptr::null_mut(),
            wFunc: FO_DELETE,
            pFrom: wide.as_ptr(),
            pTo: std::ptr::null(),
            fFlags: (FOF_NOCONFIRMATION
                | FOF_NOERRORUI
                | FOF_SILENT
                | FOF_ALLOWUNDO
                | FOF_FILESONLY
                | FOF_NOCONFIRMMKDIR) as u16,
            fAnyOperationsAborted: 0,
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: std::ptr::null(),
        };
        let code = unsafe { SHFileOperationW(&mut op) };
        (code, op.fAnyOperationsAborted != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDir(PathBuf);
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn scan_dir_respects_blocked_folders_and_calculates_exact_bytes() {
        let root = std::env::temp_dir().join(format!("gametune_unit_scan_{}", std::process::id()));
        let _guard = TestDir(root.clone());
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("NVIDIA")).unwrap();
        fs::create_dir_all(root.join("work")).unwrap();

        fs::write(root.join("NVIDIA").join("shader.bin"), vec![1u8; 512]).unwrap();
        fs::write(root.join("work").join("stale.tmp"), vec![2u8; 300]).unwrap();
        fs::write(root.join("root.log"), vec![3u8; 150]).unwrap();

        // Future cutoff => work\stale.tmp & root.log are eligible, NVIDIA\shader.bin is blocked.
        let future_cutoff = SystemTime::now() + Duration::from_secs(120);
        let plan = TempCleanupIo::scan_dir_with_cutoff(&root, future_cutoff).unwrap();
        assert_eq!(plan.files.len(), 2);
        assert_eq!(plan.bytes, 450);
        assert_eq!(plan.skipped_protected, 1);
        assert_eq!(plan.skipped_recent, 0);

        // Past cutoff => files appear recent.
        let past_cutoff = SystemTime::now() - Duration::from_secs(3600);
        let recent_plan = TempCleanupIo::scan_dir_with_cutoff(&root, past_cutoff).unwrap();
        assert_eq!(recent_plan.files.len(), 0);
        assert_eq!(recent_plan.bytes, 0);
        assert_eq!(recent_plan.skipped_recent, 2);
        assert_eq!(recent_plan.skipped_protected, 1);
    }
}
