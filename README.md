# GameTune (Rust)

Lightweight, safety-first Windows gaming and system optimizer written in Rust (`egui` + `winit` + pure-Rust GDI software renderer).

## Safety Design

- **Non-destructive Temp cleanup:** Dry-run scans `%TEMP%` before moving anything. Excludes shader caches, browser profiles, reparse points/symlinks, and files modified within the last 60 minutes. Moves files individually to the Windows Recycle Bin (`SHFileOperationW` with `FOF_ALLOWUNDO`), verifies deletion per file, and surfaces per-file lock/permission errors cleanly. Refuses cleanup if the Recycle Bin is disabled or set to immediate delete.
- **Reversible tweaks with post-write verification:** Saves pre-change registry and service states in `%LOCALAPPDATA%\GameTune\` (`tweak-backups.json` and `advanced-backups.json`) before modifying, and reads back live Windows registry/service state after applying or reverting.
- **Protected Windows components:** Security software (Windows Defender, Firewall), Microsoft Store, Xbox/Gaming Services, core networking services, and battery-protected high-power plans are strictly protected.
- **Manual-only Services & Kernel tweaks:** Windows services (`SysMain`, `WSearch`, `DiagTrack`, `Spooler`, `MapsBroker`, `RetailDemo`, `RemoteRegistry`), MMCSS game priority, network throttling index, and hibernation toggle are excluded from one-click presets and document both what they improve and what they disable.
- **Administrator UAC elevation:** Embeds a `requireAdministrator` manifest (`app.manifest`) so Windows prompts for elevation on launch, plus a real-time Action Log drawer tracking exact registry keys, paths, and results.

## Building from Source (Windows)

```powershell
cargo test --lib
cargo build --release
```

The release executable is built at `target/release/GameTune.exe`.

## Project Structure

- `src/domain.rs` — Core data models, path/service safety policies, aggregation & verification helpers, unit tests
- `src/infra/` — Windows Registry tweaks, `powercfg`, hardware/network probes, Recycle Bin temp cleanup, JSON stores
- `src/services.rs` — Application services with action logging & rollback tracking
- `src/soft_renderer.rs` — Pure-Rust CPU rasterizer + Win32 GDI `StretchDIBits` presenter
- `src/ui.rs` — Native Segoe UI / Consolas desktop interface
- `app.manifest`, `build.rs`, `assets/gametune.ico` — Embedded UAC (`requireAdministrator`), PerMonitorV2 DPI manifest, and icon
