use crate::domain::{
    format_bytes, ActionRecord, AppKind, BackgroundApp, BloatAppCandidate, DnsBenchmarkEntry,
    GpuPreferenceEntry, HardwareSnapshot, InstalledApp, PowerOverview, ReadinessTone,
    StartupEntry, TempDeleteResult, TempPlan, TweakState, UserSettings,
};
use crate::infra::{AdvancedTweaksClient, SettingsLinks};
use crate::services::GameTuneServices;
use crate::soft_renderer::SoftRenderer;
use egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Rounding, Stroke, TextStyle, Vec2};
use std::f32::consts::TAU;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavPage {
    Overview,
    Optimizations,
    Cleanup,
    Processes,
    PowerNet,
    Backups,
    Logs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptFilter {
    All,
    Standard,
    AdminServices,
    GpuProfiles,
}

#[derive(Debug, Clone)]
enum ConfirmAction {
    AutoEsports,
    BalancedPreset,
    RevertAllSafe,
    ApplyQuickTweak(String),
    RevertQuickTweak(String),
    ApplyAdvancedTweak(String),
    RevertAdvancedTweak(String),
    TrimRam,
    ToggleFso(String, bool),
    RemoveGpuPref(String),
    FlushDns,
    CloseWindow(BackgroundApp),
    CleanTemp,
    RemoveBloat(Vec<BloatAppCandidate>),
    ToggleStartup(StartupEntry, bool),
    SwitchPower(String),
    RestorePower,
}

struct ConfirmModal {
    title: String,
    body: String,
    confirm_label: String,
    action: ConfirmAction,
}

enum BgResult {
    Overview {
        hw: HardwareSnapshot,
        readiness: Vec<crate::domain::ReadinessItem>,
        power_name: String,
        game_mode_text: String,
        net_summary: String,
        tweaks: Vec<TweakState>,
        adv_active: usize,
        adv_total: usize,
        gpu_count: usize,
    },
    OptimizeData {
        tweaks: Vec<TweakState>,
        advanced: Vec<TweakState>,
        gpu_prefs: Vec<GpuPreferenceEntry>,
    },
    ProcessesData {
        ram_summary: String,
        ram_pct: f64,
        apps: Vec<BackgroundApp>,
        installed: Vec<InstalledApp>,
        startup: Vec<StartupEntry>,
        startup_errors: Vec<String>,
        bloat: Result<Vec<BloatAppCandidate>, String>,
    },
    PowerNetData {
        power: Result<PowerOverview, String>,
        net_summary: String,
    },
    DnsBench(Vec<DnsBenchmarkEntry>),
    TempScan {
        plan: Result<TempPlan, String>,
        rb_bytes: u64,
        rb_items: u64,
    },
    TempCleaned(Result<TempDeleteResult, String>),
    ActionFinished {
        ok: Result<String, String>,
        refresh: RefreshTarget,
    },
}

#[derive(Debug, Clone, Copy)]
enum RefreshTarget {
    Overview,
    Optimize,
    Processes,
    PowerNet,
}

struct Palette {
    app_bg: Color32,
    rail_bg: Color32,
    surface: Color32,
    row_bg: Color32,
    text_primary: Color32,
    text_secondary: Color32,
    border: Color32,
    accent: Color32,
    ok: Color32,
    ok_tint: Color32,
    warn: Color32,
    warn_tint: Color32,
    err: Color32,
    err_tint: Color32,
    input_bg: Color32,
    tag_bg: Color32,
}

impl Palette {
    fn for_mode(light: bool) -> Self {
        if light {
            Self {
                app_bg: Color32::from_rgb(0xF3, 0xF5, 0xF9),
                rail_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                row_bg: Color32::from_rgb(0xF6, 0xF8, 0xFC),
                text_primary: Color32::from_rgb(0x11, 0x18, 0x27),
                text_secondary: Color32::from_rgb(0x4B, 0x55, 0x63),
                border: Color32::from_rgb(0xD4, 0xDC, 0xE8),
                accent: Color32::from_rgb(0x25, 0x63, 0xEB),
                ok: Color32::from_rgb(0x16, 0xA3, 0x4A),
                ok_tint: Color32::from_rgb(0xDC, 0xFC, 0xE7),
                warn: Color32::from_rgb(0xB4, 0x53, 0x09),
                warn_tint: Color32::from_rgb(0xFE, 0xF3, 0xC7),
                err: Color32::from_rgb(0xDC, 0x26, 0x26),
                err_tint: Color32::from_rgb(0xFE, 0xE2, 0xE2),
                input_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                tag_bg: Color32::from_rgb(0xEA, 0xEE, 0xF5),
            }
        } else {
            Self {
                app_bg: Color32::from_rgb(0x0D, 0x10, 0x16),
                rail_bg: Color32::from_rgb(0x11, 0x15, 0x1D),
                surface: Color32::from_rgb(0x16, 0x1B, 0x25),
                row_bg: Color32::from_rgb(0x1C, 0x22, 0x2E),
                text_primary: Color32::from_rgb(0xED, 0xF1, 0xF7),
                text_secondary: Color32::from_rgb(0x98, 0xA2, 0xB3),
                border: Color32::from_rgb(0x25, 0x2D, 0x3D),
                accent: Color32::from_rgb(0x3B, 0x82, 0xF6),
                ok: Color32::from_rgb(0x22, 0xC5, 0x5E),
                ok_tint: Color32::from_rgb(0x12, 0x29, 0x1D),
                warn: Color32::from_rgb(0xF5, 0x9E, 0x0B),
                warn_tint: Color32::from_rgb(0x2B, 0x22, 0x12),
                err: Color32::from_rgb(0xEF, 0x44, 0x44),
                err_tint: Color32::from_rgb(0x2E, 0x16, 0x19),
                input_bg: Color32::from_rgb(0x11, 0x15, 0x1E),
                tag_bg: Color32::from_rgb(0x22, 0x29, 0x38),
            }
        }
    }
}

pub struct GameTuneApp {
    services: Arc<GameTuneServices>,
    is_admin: bool,
    page: NavPage,
    opt_filter: OptFilter,
    light_mode: bool,
    busy: bool,
    status: String,
    error_banner: String,
    success_banner: String,
    confirm: Option<ConfirmModal>,
    rx: Receiver<BgResult>,
    tx: mpsc::Sender<BgResult>,

    // Real-time Action Log drawer
    log_drawer_open: bool,
    logs: Vec<ActionRecord>,
    log_read_error: String,
    log_filter: String,

    // Overview state
    dash_hw: Option<HardwareSnapshot>,
    dash_readiness: Vec<crate::domain::ReadinessItem>,
    dash_power: String,
    dash_game_mode: String,
    dash_net: String,
    dash_tweaks_active: usize,
    dash_tweaks_total: usize,
    dash_adv_active: usize,
    dash_adv_total: usize,
    dash_gpu_count: usize,

    // Optimizations state
    opt_loaded: bool,
    tweaks: Vec<TweakState>,
    advanced_tweaks: Vec<TweakState>,
    gpu_prefs: Vec<GpuPreferenceEntry>,
    auto_power: bool,
    auto_ram: bool,
    auto_dns: bool,
    opt_search: String,

    // Processes, Startup & Apps state
    proc_loaded: bool,
    ram_summary: String,
    ram_pct: f64,
    bg_apps: Vec<BackgroundApp>,
    installed_apps: Vec<InstalledApp>,
    startup_entries: Vec<StartupEntry>,
    startup_errors: Vec<String>,
    bloat_items: Vec<(BloatAppCandidate, bool)>,
    bloat_error: String,
    app_search: String,
    app_filter: Option<AppKind>,

    // Cleanup state
    temp_plan: Option<TempPlan>,
    temp_summary: String,
    rb_summary: String,
    last_clean_result: Option<TempDeleteResult>,

    // Power & Net state
    power_net_loaded: bool,
    power_overview: Option<PowerOverview>,
    net_summary: String,
    dns_results: Vec<DnsBenchmarkEntry>,
    ping_headline: String,

    // Backups state
    quick_backup_count: usize,
    adv_backup_count: usize,
}

impl GameTuneApp {
    pub fn new(ctx: &egui::Context, services: Arc<GameTuneServices>) -> Self {
        Self::configure_fonts(ctx);
        let is_admin = services.is_admin();
        let (light_mode, settings_err) = match services.settings.load_checked() {
            Ok(s) => (s.light_mode, String::new()),
            Err(e) => (false, format!("Settings load warning: {e}")),
        };
        Self::apply_egui_theme(ctx, light_mode);
        let (tx, rx) = mpsc::channel();
        let (logs, log_read_error) = match services.log.read_all() {
            Ok(mut l) => {
                l.reverse();
                (l, String::new())
            }
            Err(e) => (Vec::new(), format!("Action log read error: {e}")),
        };
        let quick_backup_count = services.optimizer.saved_quick_backup_count();
        let adv_backup_count = services.optimizer.saved_advanced_backup_count();

        let mut app = Self {
            services,
            is_admin,
            page: NavPage::Overview,
            opt_filter: OptFilter::All,
            light_mode,
            busy: false,
            status: "Ready (read-only until you confirm a system action).".into(),
            error_banner: settings_err,
            success_banner: String::new(),
            confirm: None,
            rx,
            tx,
            log_drawer_open: false,
            logs,
            log_read_error,
            log_filter: String::new(),
            dash_hw: None,
            dash_readiness: Vec::new(),
            dash_power: "Querying...".into(),
            dash_game_mode: String::new(),
            dash_net: "Querying...".into(),
            dash_tweaks_active: 0,
            dash_tweaks_total: 14,
            dash_adv_active: 0,
            dash_adv_total: 10,
            dash_gpu_count: 0,
            opt_loaded: false,
            tweaks: Vec::new(),
            advanced_tweaks: Vec::new(),
            gpu_prefs: Vec::new(),
            auto_power: true,
            auto_ram: true,
            auto_dns: true,
            opt_search: String::new(),
            proc_loaded: false,
            ram_summary: "Click Rescan Processes to measure RAM.".into(),
            ram_pct: 0.0,
            bg_apps: Vec::new(),
            installed_apps: Vec::new(),
            startup_entries: Vec::new(),
            startup_errors: Vec::new(),
            bloat_items: Vec::new(),
            bloat_error: String::new(),
            app_search: String::new(),
            app_filter: None,
            temp_plan: None,
            temp_summary: "Not scanned yet. Protected caches and files touched in the last hour are excluded.".into(),
            rb_summary: "Click Scan Temp to inspect Recycle Bin usage and eligible files.".into(),
            last_clean_result: None,
            power_net_loaded: false,
            power_overview: None,
            net_summary: "Not queried yet.".into(),
            dns_results: Vec::new(),
            ping_headline: "Run latency test against 1.1.1.1, 8.8.8.8, and 9.9.9.9.".into(),
            quick_backup_count,
            adv_backup_count,
        };
        app.trigger_overview_scan(ctx);
        app
    }

    fn configure_fonts(ctx: &egui::Context) {
        let mut fonts = FontDefinitions::default();
        let windir = std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
        let fonts_dir = windir.join("Fonts");

        let segoe_path = fonts_dir.join("segoeui.ttf");
        if Path::new(&segoe_path).exists() {
            if let Ok(bytes) = std::fs::read(&segoe_path) {
                fonts
                    .font_data
                    .insert("segoe_ui".into(), FontData::from_owned(bytes));
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                    fam.insert(0, "segoe_ui".into());
                }
            }
        }

        let consola_path = fonts_dir.join("consola.ttf");
        if Path::new(&consola_path).exists() {
            if let Ok(bytes) = std::fs::read(&consola_path) {
                fonts
                    .font_data
                    .insert("consolas".into(), FontData::from_owned(bytes));
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
                    fam.insert(0, "consolas".into());
                }
            }
        }
        ctx.set_fonts(fonts);
    }

    fn apply_egui_theme(ctx: &egui::Context, light: bool) {
        let p = Palette::for_mode(light);
        let mut style = (*ctx.style()).clone();
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(19.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        );
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);

        let mut vis = if light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        vis.panel_fill = p.app_bg;
        vis.window_fill = p.surface;
        vis.extreme_bg_color = p.input_bg;
        vis.widgets.noninteractive.bg_fill = p.surface;
        vis.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
        vis.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
        vis.widgets.inactive.bg_fill = p.tag_bg;
        vis.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
        vis.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
        vis.widgets.hovered.bg_fill = p.row_bg;
        vis.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
        vis.widgets.active.bg_fill = p.accent;
        vis.selection.bg_fill = p.accent;
        vis.window_rounding = Rounding::same(6.0);
        vis.widgets.noninteractive.rounding = Rounding::same(5.0);
        vis.widgets.inactive.rounding = Rounding::same(5.0);
        vis.widgets.hovered.rounding = Rounding::same(5.0);
        vis.widgets.active.rounding = Rounding::same(5.0);
        style.visuals = vis;
        ctx.set_style(style);
    }

    fn trigger_overview_scan(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error_banner.clear();
        self.status = "Scanning hardware, power scheme, and live registry tweak states...".into();
        let svc = self.services.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let hw = svc.hardware.read();
            let gm = svc.game_mode.read();
            let net = svc.network.read_adapter();
            let tweaks = svc.optimizer.read_tweaks();
            let adv = svc.optimizer.read_advanced_tweaks();
            let gpu_count = svc.readiness.read_per_app_gpu_preferences().len();
            let power_name = match svc.power.load() {
                Ok(ov) => ov.active_name,
                Err(e) => format!("Error ({e})"),
            };
            let readiness = svc.readiness.evaluate(&hw, &gm, &net);
            let adv_active = adv.iter().filter(|t| t.is_optimized).count();
            let adv_total = adv.len();
            if let Err(e) = tx.send(BgResult::Overview {
                hw,
                readiness,
                power_name,
                game_mode_text: format!("{} — {}", gm.status, gm.detail),
                net_summary: net.summary,
                tweaks,
                adv_active,
                adv_total,
                gpu_count,
            }) {
                eprintln!("Channel send failed: {e}");
            }
            ctx.request_repaint();
        });
    }

    fn trigger_optimize_scan(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.opt_loaded = true;
        self.error_banner.clear();
        self.status = "Querying live HKCU/HKLM registry keys, service Start DWORDs, and GPU profiles...".into();
        let svc = self.services.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tweaks = svc.optimizer.read_tweaks();
            let advanced = svc.optimizer.read_advanced_tweaks();
            let gpu_prefs = svc.readiness.read_per_app_gpu_preferences();
            if let Err(e) = tx.send(BgResult::OptimizeData {
                tweaks,
                advanced,
                gpu_prefs,
            }) {
                eprintln!("Channel send failed: {e}");
            }
            ctx.request_repaint();
        });
    }

    fn trigger_processes_scan(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.proc_loaded = true;
        self.error_banner.clear();
        self.status = "Reading RAM counters, visible windows, Run keys, and UWP packages...".into();
        let svc = self.services.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mem = svc.ram.read_memory_status();
            let ram_summary = if mem.total_bytes > 0 {
                format!(
                    "{} used / {} total · {} free ({:.1}% used)",
                    format_bytes(mem.used_bytes()),
                    format_bytes(mem.total_bytes),
                    format_bytes(mem.available_bytes),
                    mem.used_percent
                )
            } else {
                "GlobalMemoryStatusEx returned unavailable.".into()
            };
            let apps = svc.background.read();
            let installed = svc.apps.read();
            let (startup, startup_errors) = svc.startup.read_checked();
            let bloat = svc.debloat.scan_bloat_apps();
            if let Err(e) = tx.send(BgResult::ProcessesData {
                ram_summary,
                ram_pct: mem.used_percent,
                apps,
                installed,
                startup,
                startup_errors,
                bloat,
            }) {
                eprintln!("Channel send failed: {e}");
            }
            ctx.request_repaint();
        });
    }

    fn trigger_power_net_scan(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.power_net_loaded = true;
        self.error_banner.clear();
        self.status = "Reading powercfg schemes and active network adapter...".into();
        let svc = self.services.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let power = svc.power.load();
            let net = svc.network.read_adapter();
            if let Err(e) = tx.send(BgResult::PowerNetData {
                power,
                net_summary: format!("{} — {}", net.summary, net.detail),
            }) {
                eprintln!("Channel send failed: {e}");
            }
            ctx.request_repaint();
        });
    }

    fn trigger_dns_bench(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.ping_headline = "Pinging 1.1.1.1, 8.8.8.8, and 9.9.9.9...".into();
        self.status = "Running ICMP DNS latency test...".into();
        let svc = self.services.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = svc.network.benchmark_dns();
            if let Err(e) = tx.send(BgResult::DnsBench(res)) {
                eprintln!("Channel send failed: {e}");
            }
            ctx.request_repaint();
        });
    }

    fn trigger_temp_scan(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error_banner.clear();
        self.status = "Scanning %TEMP% for dry-run preview (read-only)...".into();
        let svc = self.services.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let plan = svc.temp.scan();
            let (rb_bytes, rb_items) = svc.temp.query_recycle_bin_usage();
            if let Err(e) = tx.send(BgResult::TempScan {
                plan,
                rb_bytes,
                rb_items,
            }) {
                eprintln!("Channel send failed: {e}");
            }
            ctx.request_repaint();
        });
    }

    fn run_confirmed(&mut self, action: ConfirmAction, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error_banner.clear();
        self.success_banner.clear();
        self.status = "Applying and verifying change...".into();

        let svc = self.services.clone();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let auto_power = self.auto_power;
        let auto_ram = self.auto_ram;
        let auto_dns = self.auto_dns;
        let plan_opt = self.temp_plan.clone();
        let on_overview = self.page == NavPage::Overview;

        std::thread::spawn(move || {
            if let ConfirmAction::CleanTemp = action {
                let res = match plan_opt {
                    Some(p) => svc.temp.delete(&p),
                    None => Err("Run a Temp dry-run scan first.".into()),
                };
                if let Err(e) = tx.send(BgResult::TempCleaned(res)) {
                    eprintln!("Channel send failed: {e}");
                }
                ctx_clone.request_repaint();
                return;
            }

            let opt_target = if on_overview {
                RefreshTarget::Overview
            } else {
                RefreshTarget::Optimize
            };
            let (ok, refresh) = match action {
                ConfirmAction::AutoEsports => (
                    svc.optimizer
                        .run_auto_optimize(auto_power, auto_ram, auto_dns)
                        .map(|s| s.detail),
                    opt_target,
                ),
                ConfirmAction::BalancedPreset => (
                    svc.optimizer
                        .run_balanced_preset(auto_ram, auto_dns)
                        .map(|s| s.detail),
                    opt_target,
                ),
                ConfirmAction::RevertAllSafe => (
                    svc.optimizer.revert_all_tweaks(),
                    opt_target,
                ),
                ConfirmAction::ApplyQuickTweak(id) => (
                    svc.optimizer.apply_tweak(&id),
                    opt_target,
                ),
                ConfirmAction::RevertQuickTweak(id) => (
                    svc.optimizer.revert_tweak(&id),
                    opt_target,
                ),
                ConfirmAction::ApplyAdvancedTweak(id) => (
                    svc.optimizer.apply_advanced_tweak(&id),
                    opt_target,
                ),
                ConfirmAction::RevertAdvancedTweak(id) => (
                    svc.optimizer.revert_advanced_tweak(&id),
                    opt_target,
                ),
                ConfirmAction::TrimRam => (
                    Ok(svc.optimizer.trim_ram().summary),
                    if on_overview {
                        RefreshTarget::Overview
                    } else {
                        RefreshTarget::Processes
                    },
                ),
                ConfirmAction::ToggleFso(path, disable) => (
                    svc.optimizer.toggle_game_fullscreen_opt(&path, disable),
                    RefreshTarget::Optimize,
                ),
                ConfirmAction::RemoveGpuPref(path) => (
                    svc.optimizer.remove_gpu_preference(&path),
                    RefreshTarget::Optimize,
                ),
                ConfirmAction::FlushDns => (
                    svc.user_actions.flush_dns_cache(),
                    RefreshTarget::PowerNet,
                ),
                ConfirmAction::CloseWindow(app) => {
                    let res = svc.user_actions.close_window_gracefully(&app);
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    (res, RefreshTarget::Processes)
                }
                ConfirmAction::CleanTemp => unreachable!(),
                ConfirmAction::RemoveBloat(cands) => {
                    let (removed, errs) = svc.optimizer.remove_bloat_apps(&cands);
                    let res = if errs.is_empty() {
                        Ok(format!("Removed {removed} optional Store package(s)."))
                    } else {
                        Err(format!(
                            "Removed {removed} package(s); errors: {}",
                            errs.join("; ")
                        ))
                    };
                    (res, RefreshTarget::Processes)
                }
                ConfirmAction::ToggleStartup(entry, enable) => (
                    svc.optimizer.set_startup_enabled(&entry, enable),
                    RefreshTarget::Processes,
                ),
                ConfirmAction::SwitchPower(guid) => (
                    svc.power.switch(&guid),
                    RefreshTarget::PowerNet,
                ),
                ConfirmAction::RestorePower => (
                    svc.power.restore(),
                    RefreshTarget::PowerNet,
                ),
            };
            if let Err(e) = tx.send(BgResult::ActionFinished { ok, refresh }) {
                eprintln!("Channel send failed: {e}");
            }
            ctx_clone.request_repaint();
        });
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            self.busy = false;
            match msg {
                BgResult::Overview {
                    hw,
                    readiness,
                    power_name,
                    game_mode_text,
                    net_summary,
                    tweaks,
                    adv_active,
                    adv_total,
                    gpu_count,
                } => {
                    self.dash_tweaks_active = tweaks.iter().filter(|t| t.is_optimized).count();
                    self.dash_tweaks_total = tweaks.len();
                    self.tweaks = tweaks;
                    self.dash_hw = Some(hw);
                    self.dash_readiness = readiness;
                    self.dash_power = power_name;
                    self.dash_game_mode = game_mode_text;
                    self.dash_net = net_summary;
                    self.dash_adv_active = adv_active;
                    self.dash_adv_total = adv_total;
                    self.dash_gpu_count = gpu_count;
                    self.quick_backup_count = self.services.optimizer.saved_quick_backup_count();
                    self.adv_backup_count = self.services.optimizer.saved_advanced_backup_count();
                    self.status = "Overview refreshed from live Windows registry and WMI/Win32 counters.".into();
                }
                BgResult::OptimizeData {
                    tweaks,
                    advanced,
                    gpu_prefs,
                } => {
                    self.dash_tweaks_active = tweaks.iter().filter(|t| t.is_optimized).count();
                    self.dash_tweaks_total = tweaks.len();
                    self.dash_adv_active = advanced.iter().filter(|t| t.is_optimized).count();
                    self.dash_adv_total = advanced.len();
                    self.dash_gpu_count = gpu_prefs.len();
                    self.tweaks = tweaks;
                    self.advanced_tweaks = advanced;
                    self.gpu_prefs = gpu_prefs;
                    self.quick_backup_count = self.services.optimizer.saved_quick_backup_count();
                    self.adv_backup_count = self.services.optimizer.saved_advanced_backup_count();
                    self.status = "Optimization states read back and verified from Windows registry.".into();
                }
                BgResult::ProcessesData {
                    ram_summary,
                    ram_pct,
                    apps,
                    installed,
                    startup,
                    startup_errors,
                    bloat,
                } => {
                    self.ram_summary = ram_summary;
                    self.ram_pct = ram_pct;
                    self.bg_apps = apps;
                    self.installed_apps = installed;
                    self.startup_entries = startup;
                    self.startup_errors = startup_errors;
                    match bloat {
                        Ok(list) => {
                            self.bloat_items = list.into_iter().map(|b| (b, false)).collect();
                            self.bloat_error.clear();
                        }
                        Err(e) => {
                            self.bloat_items.clear();
                            self.bloat_error = e;
                        }
                    }
                    self.status = format!(
                        "Loaded {} open windows, {} startup items, {} installed apps.",
                        self.bg_apps.len(),
                        self.startup_entries.len(),
                        self.installed_apps.len()
                    );
                }
                BgResult::PowerNetData { power, net_summary } => {
                    self.net_summary = net_summary;
                    match power {
                        Ok(ov) => {
                            self.status = format!("Active power plan: {}", ov.active_name);
                            self.power_overview = Some(ov);
                        }
                        Err(e) => {
                            self.error_banner = e;
                        }
                    }
                }
                BgResult::DnsBench(entries) => {
                    if let Some(best) = entries.iter().find(|e| e.avg_ms.is_some()) {
                        self.ping_headline = format!(
                            "Fastest DNS measured: {} ({}) at {:.1} ms avg.",
                            best.provider,
                            best.ip,
                            best.avg_ms.unwrap_or(0.0)
                        );
                    } else {
                        self.ping_headline = "No ICMP replies from public DNS targets.".into();
                    }
                    self.dns_results = entries;
                    self.status = "DNS ping benchmark complete.".into();
                }
                BgResult::TempScan {
                    plan,
                    rb_bytes,
                    rb_items,
                } => {
                    self.rb_summary = format!(
                        "Recycle Bin currently holds {rb_items} item(s) ({}).",
                        format_bytes(rb_bytes)
                    );
                    match plan {
                        Ok(p) => {
                            let cap = if p.hit_file_cap {
                                " [capped at 20,000 files]"
                            } else {
                                ""
                            };
                            self.temp_summary = format!(
                                "Dry-run preview: {} file(s) ({}) in {}. Skipped: {} recent (<1h), {} protected/cache, {} unreadable.{cap}",
                                p.files.len(),
                                format_bytes(p.bytes),
                                p.root,
                                p.skipped_recent,
                                p.skipped_protected,
                                p.skipped_unreadable
                            );
                            self.status = format!(
                                "Dry-run scan ready: {} files ({}).",
                                p.files.len(),
                                format_bytes(p.bytes)
                            );
                            self.temp_plan = Some(p);
                        }
                        Err(e) => {
                            self.error_banner = e;
                        }
                    }
                }
                BgResult::TempCleaned(res) => {
                    self.refresh_logs();
                    match res {
                        Ok(summary) => {
                            if summary.failed_count > 0 && summary.moved_count == 0 {
                                self.error_banner = summary.detail.clone();
                                self.status = "Cleanup failed (all targeted files locked or denied).".into();
                            } else if summary.failed_count > 0 {
                                self.error_banner = format!(
                                    "{} file(s) failed to move to Recycle Bin (see Per-File Failures below).",
                                    summary.failed_count
                                );
                                self.success_banner = summary.detail.clone();
                                self.status = summary.detail.clone();
                            } else {
                                self.success_banner = summary.detail.clone();
                                self.status = summary.detail.clone();
                            }
                            self.last_clean_result = Some(summary);
                        }
                        Err(err) => {
                            self.error_banner = err.clone();
                            self.status = "Temp cleanup aborted before deleting files.".into();
                        }
                    }
                    self.temp_plan = None;
                    self.trigger_temp_scan(ctx);
                }
                BgResult::ActionFinished { ok, refresh } => {
                    self.refresh_logs();
                    match ok {
                        Ok(msg) => {
                            self.success_banner = msg.clone();
                            self.status = msg;
                        }
                        Err(err) => {
                            self.error_banner = err.clone();
                            self.status = "Action failed — see banner or Action Log for exact OS error.".into();
                        }
                    }
                    match refresh {
                        RefreshTarget::Overview => self.trigger_overview_scan(ctx),
                        RefreshTarget::Optimize => self.trigger_optimize_scan(ctx),
                        RefreshTarget::Processes => self.trigger_processes_scan(ctx),
                        RefreshTarget::PowerNet => self.trigger_power_net_scan(ctx),
                    }
                }
            }
        }
    }

    fn refresh_logs(&mut self) {
        match self.services.log.read_all() {
            Ok(mut all) => {
                all.reverse();
                self.logs = all;
                self.log_read_error.clear();
            }
            Err(e) => {
                self.log_read_error = format!("Could not load action log: {e}");
            }
        }
        self.quick_backup_count = self.services.optimizer.saved_quick_backup_count();
        self.adv_backup_count = self.services.optimizer.saved_advanced_backup_count();
    }

    fn panel<R>(ui: &mut egui::Ui, p: &Palette, add: impl FnOnce(&mut egui::Ui) -> R) {
        egui::Frame::none()
            .fill(p.surface)
            .stroke(Stroke::new(1.0_f32, p.border))
            .rounding(Rounding::same(6.0))
            .inner_margin(Margin::same(14.0))
            .show(ui, add);
    }

    fn tag(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32, border: Color32) {
        egui::Frame::none()
            .fill(bg)
            .stroke(Stroke::new(1.0_f32, border))
            .rounding(Rounding::same(4.0))
            .inner_margin(Margin::symmetric(6.0, 2.0))
            .show(ui, |ui| {
                ui.label(RichText::new(text).size(11.0).strong().color(fg));
            });
    }

    fn primary_btn(ui: &mut egui::Ui, label: &str, p: &Palette, enabled: bool) -> egui::Response {
        ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(label).size(12.5).color(Color32::WHITE).strong())
                .fill(p.accent)
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(5.0))
                .min_size(Vec2::new(0.0, 28.0)),
        )
    }

    fn secondary_btn(ui: &mut egui::Ui, label: &str, p: &Palette, enabled: bool) -> egui::Response {
        ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(label).size(12.5).color(p.text_primary))
                .fill(p.tag_bg)
                .stroke(Stroke::new(1.0_f32, p.border))
                .rounding(Rounding::same(5.0))
                .min_size(Vec2::new(0.0, 28.0)),
        )
    }

    fn toggle_switch(ui: &mut egui::Ui, on: bool, p: &Palette, enabled: bool) -> egui::Response {
        let desired = Vec2::new(42.0, 22.0);
        let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let alpha = if enabled { 1.0 } else { 0.4 };
            let bg = if on { p.accent } else { p.tag_bg }.gamma_multiply(alpha);
            let border = if on { p.accent } else { p.border }.gamma_multiply(alpha);
            ui.painter()
                .rect(rect, Rounding::same(11.0), bg, Stroke::new(1.0_f32, border));
            let knob_x = if on {
                rect.right() - 11.0
            } else {
                rect.left() + 11.0
            };
            let knob_col = if on { Color32::WHITE } else { p.text_secondary };
            ui.painter()
                .circle_filled(egui::pos2(knob_x, rect.center().y), 7.5, knob_col);
        }
        resp
    }

    fn draw_ring_gauge(
        ui: &mut egui::Ui,
        label: &str,
        center_text: &str,
        sub_text: &str,
        fraction: f32,
        ring_color: Color32,
        p: &Palette,
    ) {
        ui.vertical(|ui| {
            let size = 76.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(size, size), egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                let center = rect.center();
                let radius = 31.0;
                let painter = ui.painter();
                painter.circle_stroke(center, radius, Stroke::new(6.0_f32, p.tag_bg));

                let clamped = fraction.clamp(0.0, 1.0);
                if clamped > 0.005 {
                    let steps = (48.0 * clamped).ceil().max(4.0) as usize;
                    let start_angle = -TAU / 4.0;
                    let mut pts = Vec::with_capacity(steps + 1);
                    for i in 0..=steps {
                        let a = start_angle + (TAU * clamped) * (i as f32 / steps as f32);
                        pts.push(egui::pos2(center.x + radius * a.cos(), center.y + radius * a.sin()));
                    }
                    painter.add(egui::Shape::line(pts, Stroke::new(6.0_f32, ring_color)));
                }
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    center_text,
                    FontId::new(14.5, FontFamily::Proportional),
                    p.text_primary,
                );
            }
            ui.label(RichText::new(label).size(12.5).strong());
            ui.label(
                RichText::new(sub_text)
                    .size(11.0)
                    .color(p.text_secondary),
            );
        });
    }

    fn draw_brand_gauge_icon(ui: &mut egui::Ui, p: &Palette) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), egui::Sense::hover());
        if ui.is_rect_visible(rect) {
            let c = rect.center();
            let painter = ui.painter();
            painter.rect(rect, Rounding::same(6.0), p.ok_tint, Stroke::new(1.0_f32, p.ok));
            // Speedometer arc
            let mut pts = Vec::new();
            for i in 0..=14 {
                let a = std::f32::consts::PI * 0.8 + (std::f32::consts::PI * 1.4) * (i as f32 / 14.0);
                pts.push(egui::pos2(c.x + 8.5 * a.cos(), c.y + 1.0 + 8.5 * a.sin()));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(2.2_f32, p.ok)));
            // Upward needle / arrow
            painter.line_segment(
                [egui::pos2(c.x - 1.5, c.y + 2.0), egui::pos2(c.x + 4.5, c.y - 4.0)],
                Stroke::new(2.2_f32, p.ok),
            );
            painter.circle_filled(egui::pos2(c.x - 1.5, c.y + 2.0), 2.0, p.ok);
        }
    }
}

impl GameTuneApp {
    fn update(&mut self, ctx: &egui::Context) {
        self.poll_background(ctx);
        let p = Palette::for_mode(self.light_mode);

        // Top Bar
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::none()
                    .fill(p.rail_bg)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(Margin::symmetric(14.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    Self::draw_brand_gauge_icon(ui, &p);
                    ui.label(RichText::new("GameTune").size(16.0).strong().color(p.text_primary));
                    if self.is_admin {
                        Self::tag(ui, "ADMINISTRATOR", p.ok, p.ok_tint, p.ok);
                    } else {
                        Self::tag(ui, "STANDARD USER", p.warn, p.warn_tint, p.warn);
                    }
                    ui.label(
                        RichText::new(format!(
                            "Backups: {} HKCU · {} HKLM",
                            self.quick_backup_count, self.adv_backup_count
                        ))
                        .monospace()
                        .size(11.5)
                        .color(p.text_secondary),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.is_admin
                            && Self::secondary_btn(ui, "Restart as Admin", &p, !self.busy).clicked()
                        {
                            match self.services.relaunch_as_admin() {
                                Ok(()) => std::process::exit(0),
                                Err(e) => self.error_banner = e,
                            }
                        }
                        let theme_lbl = if self.light_mode { "Dark Mode" } else { "Light Mode" };
                        if Self::secondary_btn(ui, theme_lbl, &p, true).clicked() {
                            self.light_mode = !self.light_mode;
                            if let Err(e) = self.services.settings.save(&UserSettings {
                                light_mode: self.light_mode,
                            }) {
                                self.error_banner = format!("Could not save theme setting: {e}");
                            }
                            Self::apply_egui_theme(ctx, self.light_mode);
                        }
                        if Self::secondary_btn(ui, "Refresh", &p, !self.busy).clicked() {
                            match self.page {
                                NavPage::Overview => self.trigger_overview_scan(ctx),
                                NavPage::Cleanup => self.trigger_temp_scan(ctx),
                                NavPage::Optimizations => self.trigger_optimize_scan(ctx),
                                NavPage::Processes => self.trigger_processes_scan(ctx),
                                NavPage::PowerNet => self.trigger_power_net_scan(ctx),
                                NavPage::Backups | NavPage::Logs => self.refresh_logs(),
                            }
                        }
                    });
                });
            });

        // Left Sidebar (Hone / Ashampoo WinOptimizer clean icon+text style)
        egui::SidePanel::left("nav_rail")
            .resizable(false)
            .exact_width(194.0)
            .frame(
                egui::Frame::none()
                    .fill(p.rail_bg)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(Margin::same(12.0)),
            )
            .show(ctx, |ui| {
                let nav_items = [
                    (NavPage::Overview, "Home"),
                    (NavPage::Optimizations, "Optimizations"),
                    (NavPage::Cleanup, "Temp Cleanup"),
                    (NavPage::Processes, "Processes"),
                    (NavPage::PowerNet, "Power & Network"),
                    (NavPage::Backups, "Backups"),
                    (NavPage::Logs, "Action Logs"),
                ];
                for (target, title) in nav_items {
                    let selected = self.page == target;
                    let fill = if selected { p.row_bg } else { Color32::TRANSPARENT };
                    let text_col = if selected { p.accent } else { p.text_primary };
                    let btn = egui::Button::new(RichText::new(title).size(13.5).strong().color(text_col))
                        .fill(fill)
                        .stroke(if selected {
                            Stroke::new(1.0_f32, p.accent)
                        } else {
                            Stroke::NONE
                        })
                        .rounding(Rounding::same(5.0))
                        .min_size(Vec2::new(ui.available_width(), 34.0));
                    if ui.add(btn).clicked() {
                        self.page = target;
                        self.error_banner.clear();
                        self.success_banner.clear();
                        match target {
                            NavPage::Optimizations if !self.opt_loaded => {
                                self.trigger_optimize_scan(ctx);
                            }
                            NavPage::Processes if !self.proc_loaded => {
                                self.trigger_processes_scan(ctx);
                            }
                            NavPage::PowerNet if !self.power_net_loaded => {
                                self.trigger_power_net_scan(ctx);
                            }
                            NavPage::Backups | NavPage::Logs => self.refresh_logs(),
                            _ => {}
                        }
                    }
                    ui.add_space(3.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    egui::Frame::none()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .rounding(Rounding::same(5.0))
                        .inner_margin(Margin::same(9.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Safety Active: Defender, Store, Xbox & network services protected.")
                                    .size(11.5)
                                    .color(p.text_secondary),
                            );
                        });
                });
            });

        // Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::none()
                    .fill(p.rail_bg)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(Margin::symmetric(14.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.spinner();
                    }
                    ui.label(RichText::new(&self.status).size(12.0).color(p.text_secondary));
                });
            });

        // Collapsible Real-Time Action Log Drawer
        egui::TopBottomPanel::bottom("action_log_drawer")
            .frame(
                egui::Frame::none()
                    .fill(p.rail_bg)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(Margin::symmetric(14.0, 7.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let toggle_lbl = if self.log_drawer_open {
                        format!("▼ Action Log ({})", self.logs.len())
                    } else {
                        format!("▶ Action Log ({})", self.logs.len())
                    };
                    if Self::secondary_btn(ui, &toggle_lbl, &p, true).clicked() {
                        self.log_drawer_open = !self.log_drawer_open;
                        if self.log_drawer_open {
                            self.refresh_logs();
                        }
                    }
                    if let Some(latest) = self.logs.first() {
                        let ts = latest.utc.get(11..19).unwrap_or(&latest.utc);
                        let col = match latest.result.as_str() {
                            "Succeeded" => p.ok,
                            "Partial" => p.warn,
                            "Failed" => p.err,
                            _ => p.text_secondary,
                        };
                        Self::tag(ui, &latest.result, col, p.surface, col);
                        let target_txt = latest
                            .target
                            .as_deref()
                            .filter(|t| !t.is_empty())
                            .map(|t| format!(" | {t}"))
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(format!("[{ts}Z] {}{target_txt}", latest.summary))
                                .monospace()
                                .size(11.5)
                                .color(p.text_secondary),
                        );
                    } else {
                        ui.label(
                            RichText::new("No write actions recorded yet.")
                                .monospace()
                                .size(11.5)
                                .color(p.text_secondary),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Self::secondary_btn(ui, "Open Log Dir", &p, true).clicked() {
                            let dir = self.services.log.directory_path().clone();
                            if let Err(e) = std::process::Command::new("explorer.exe").arg(dir).spawn() {
                                self.error_banner = format!("Could not open log folder: {e}");
                            }
                        }
                    });
                });

                if !self.log_read_error.is_empty() {
                    ui.label(RichText::new(&self.log_read_error).size(11.5).color(p.err));
                }

                if self.log_drawer_open {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("drawer_log_scroll")
                        .max_height(155.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for r in self.logs.iter().take(40) {
                                let ts = r.utc.get(11..19).unwrap_or(&r.utc);
                                let col = match r.result.as_str() {
                                    "Succeeded" => p.ok,
                                    "Partial" => p.warn,
                                    "Failed" => p.err,
                                    _ => p.text_secondary,
                                };
                                let target = r
                                    .target
                                    .as_deref()
                                    .filter(|t| !t.is_empty())
                                    .unwrap_or("-");
                                let detail = if r.detail.is_empty() {
                                    String::new()
                                } else {
                                    format!(" — {}", r.detail)
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!("[{ts}Z]"))
                                            .monospace()
                                            .size(11.5)
                                            .color(p.text_secondary),
                                    );
                                    ui.label(
                                        RichText::new(format!("[{}]", r.result))
                                            .monospace()
                                            .size(11.5)
                                            .strong()
                                            .color(col),
                                    );
                                    ui.label(
                                        RichText::new(format!("{} | {target}{detail}", r.summary))
                                            .monospace()
                                            .size(11.5)
                                            .color(p.text_primary),
                                    );
                                });
                            }
                        });
                }
            });

        // Main Content Panel
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(p.app_bg)
                    .inner_margin(Margin::same(18.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if !self.error_banner.is_empty() {
                            egui::Frame::none()
                                .fill(p.err_tint)
                                .stroke(Stroke::new(1.0_f32, p.err))
                                .rounding(Rounding::same(5.0))
                                .inner_margin(Margin::same(10.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("ERROR: {}", self.error_banner))
                                                .size(13.0)
                                                .color(p.err)
                                                .strong(),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if Self::secondary_btn(ui, "Dismiss", &p, true)
                                                    .clicked()
                                                {
                                                    self.error_banner.clear();
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(10.0);
                        }
                        if !self.success_banner.is_empty() {
                            egui::Frame::none()
                                .fill(p.ok_tint)
                                .stroke(Stroke::new(1.0_f32, p.ok))
                                .rounding(Rounding::same(5.0))
                                .inner_margin(Margin::same(10.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("OK: {}", self.success_banner))
                                                .size(13.0)
                                                .color(p.ok)
                                                .strong(),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if Self::secondary_btn(ui, "Dismiss", &p, true)
                                                    .clicked()
                                                {
                                                    self.success_banner.clear();
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(10.0);
                        }

                        match self.page {
                            NavPage::Overview => self.render_overview(ui, ctx, &p),
                            NavPage::Optimizations => self.render_optimizations(ui, ctx, &p),
                            NavPage::Cleanup => self.render_cleanup(ui, ctx, &p),
                            NavPage::Processes => self.render_processes(ui, ctx, &p),
                            NavPage::PowerNet => self.render_power_net(ui, ctx, &p),
                            NavPage::Backups => self.render_backups(ui, ctx, &p),
                            NavPage::Logs => self.render_logs_page(ui, &p),
                        }
                    });
            });

        // Confirmation Modal Dialog
        if let Some(modal) = &self.confirm {
            let mut open = true;
            let mut confirmed = false;
            let mut cancelled = false;
            egui::Window::new(&modal.title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(500.0)
                .max_width(540.0)
                .open(&mut open)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        ui.label(RichText::new(&modal.body).size(13.0).color(p.text_primary));
                    });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if Self::secondary_btn(ui, "Cancel", &p, true).clicked() {
                            cancelled = true;
                        }
                        if Self::primary_btn(ui, &modal.confirm_label, &p, true).clicked() {
                            confirmed = true;
                        }
                    });
                });
            if confirmed {
                let act = self.confirm.take().unwrap().action;
                self.run_confirmed(act, ctx);
            } else if cancelled || !open {
                self.confirm = None;
            }
        }
    }
}

impl GameTuneApp {
    fn render_overview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Welcome to GameTune").size(20.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Self::primary_btn(ui, "All Optimizations", p, true).clicked() {
                    self.page = NavPage::Optimizations;
                    if !self.opt_loaded {
                        self.trigger_optimize_scan(ctx);
                    }
                }
                if Self::secondary_btn(ui, "Rescan System", p, !self.busy).clicked() {
                    self.trigger_overview_scan(ctx);
                }
            });
        });
        ui.add_space(10.0);

        // Top 3 Stat Cards (Hone style, 100% real data)
        let third_w = ((ui.available_width() - 20.0) / 3.0).max(200.0);
        ui.horizontal(|ui| {
            // Card 1: Active Optimizations
            ui.allocate_ui(Vec2::new(third_w, 104.0), |ui| {
                Self::panel(ui, p, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} / {}",
                                self.dash_tweaks_active + self.dash_adv_active,
                                self.dash_tweaks_total + self.dash_adv_total
                            ))
                            .size(21.0)
                            .strong()
                            .color(p.ok),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            Self::tag(ui, "ACTIVE", p.ok, p.ok_tint, p.ok);
                        });
                    });
                    ui.label(RichText::new("Optimizations Active").size(12.5).color(p.text_secondary));
                    ui.add_space(6.0);
                    if Self::secondary_btn(ui, "View Optimizations", p, true).clicked() {
                        self.page = NavPage::Optimizations;
                        if !self.opt_loaded {
                            self.trigger_optimize_scan(ctx);
                        }
                    }
                });
            });
            ui.add_space(10.0);

            // Card 2: Backups / Restore State
            ui.allocate_ui(Vec2::new(third_w, 104.0), |ui| {
                Self::panel(ui, p, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{}", self.quick_backup_count + self.adv_backup_count))
                                .size(21.0)
                                .strong()
                                .color(p.accent),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            Self::tag(ui, "REVERSIBLE", p.accent, p.tag_bg, p.accent);
                        });
                    });
                    ui.label(RichText::new("Saved Backups Ready").size(12.5).color(p.text_secondary));
                    ui.add_space(6.0);
                    if Self::secondary_btn(ui, "Manage Backups", p, true).clicked() {
                        self.page = NavPage::Backups;
                        self.refresh_logs();
                    }
                });
            });
            ui.add_space(10.0);

            // Card 3: Power & GPU Profiles
            ui.allocate_ui(Vec2::new(third_w, 104.0), |ui| {
                Self::panel(ui, p, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{}", self.dash_gpu_count))
                                .size(21.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            Self::tag(ui, &self.dash_power, p.ok, p.ok_tint, p.ok);
                        });
                    });
                    ui.label(RichText::new("Game GPU Profiles").size(12.5).color(p.text_secondary));
                    ui.add_space(6.0);
                    if Self::secondary_btn(ui, "Power & Network", p, true).clicked() {
                        self.page = NavPage::PowerNet;
                        if !self.power_net_loaded {
                            self.trigger_power_net_scan(ctx);
                        }
                    }
                });
            });
        });
        ui.add_space(12.0);

        // Two-Column Hone Split: Left = Quick Toggle List, Right = Live Circular Gauges + Shortcuts
        let total_w = ui.available_width();
        let left_w = (total_w * 0.56).max(340.0);
        let right_w = (total_w - left_w - 12.0).max(260.0);

        ui.horizontal_top(|ui| {
            // Left Column: Quick Optimizations (Hone row list)
            ui.allocate_ui(Vec2::new(left_w, 10.0), |ui| {
                Self::panel(ui, p, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Your Optimizations").size(15.0).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Self::secondary_btn(ui, "Apply Safe Preset", p, !self.busy).clicked()
                            {
                                let pending =
                                    self.tweaks.iter().filter(|t| !t.is_optimized).count();
                                self.confirm = Some(ConfirmModal {
                                    title: "Apply Safe Gaming Preset (HKCU)".into(),
                                    body: format!(
                                        "Applies {pending} remaining safe current-user optimizations + optional RAM trim & DNS flush.\n\nWindows Services are strictly excluded and original registry values are backed up first."
                                    ),
                                    confirm_label: "Apply Safe Preset".into(),
                                    action: ConfirmAction::AutoEsports,
                                });
                            }
                        });
                    });
                    ui.add_space(4.0);

                    let featured_ids = [
                        "game_mode",
                        "disable_game_dvr",
                        "windowed_opt",
                        "disable_mouse_accel",
                        "reduce_bg_apps",
                        "disable_widgets",
                    ];
                    let tweaks_snap: Vec<TweakState> = self
                        .tweaks
                        .iter()
                        .filter(|t| featured_ids.contains(&t.id))
                        .cloned()
                        .collect();

                    if tweaks_snap.is_empty() {
                        ui.label(
                            RichText::new("Scanning Windows optimizations...")
                                .size(12.5)
                                .color(p.text_secondary),
                        );
                    } else {
                        for t in tweaks_snap {
                            ui.add_space(4.0);
                            egui::Frame::none()
                                .fill(p.row_bg)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .rounding(Rounding::same(5.0))
                                .inner_margin(Margin::symmetric(12.0, 9.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(t.name).size(13.5).strong());
                                                if let Some(ref err) = t.error_note {
                                                    Self::tag(ui, "ERROR", p.err, p.err_tint, p.err);
                                                    ui.label(
                                                        RichText::new(err)
                                                            .size(11.5)
                                                            .color(p.err),
                                                    );
                                                }
                                            });
                                            ui.label(
                                                RichText::new(t.description)
                                                    .size(12.0)
                                                    .color(p.text_secondary),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let can_toggle =
                                                    !self.busy && (!t.is_optimized || t.can_revert);
                                                if Self::toggle_switch(
                                                    ui,
                                                    t.is_optimized,
                                                    p,
                                                    can_toggle,
                                                )
                                                .clicked()
                                                {
                                                    if t.is_optimized {
                                                        self.confirm = Some(ConfirmModal {
                                                            title: format!("Revert {}", t.name),
                                                            body: format!(
                                                                "Target: {}\n\nRestores saved original registry value.",
                                                                t.target_path
                                                            ),
                                                            confirm_label: "Revert".into(),
                                                            action: ConfirmAction::RevertQuickTweak(
                                                                t.id.into(),
                                                            ),
                                                        });
                                                    } else {
                                                        self.confirm = Some(ConfirmModal {
                                                            title: format!("Enable {}", t.name),
                                                            body: format!(
                                                                "Target: {}\n\nImproves: {}\nTrade-off: {}",
                                                                t.target_path,
                                                                t.benefit,
                                                                t.downside
                                                            ),
                                                            confirm_label: "Apply".into(),
                                                            action: ConfirmAction::ApplyQuickTweak(
                                                                t.id.into(),
                                                            ),
                                                        });
                                                    }
                                                }
                                            },
                                        );
                                    });
                                });
                        }
                    }
                });
            });

            ui.add_space(12.0);

            // Right Column: Circular Live Rings + Shortcuts
            ui.allocate_ui(Vec2::new(right_w, 10.0), |ui| {
                Self::panel(ui, p, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Live System Telemetry").size(15.0).strong());
                    ui.add_space(8.0);
                    let ram_frac = self
                        .dash_hw
                        .as_ref()
                        .and_then(|h| h.ram_used_percent)
                        .unwrap_or(0.0) as f32
                        / 100.0;
                    let tweak_frac = if self.dash_tweaks_total > 0 {
                        self.dash_tweaks_active as f32 / self.dash_tweaks_total as f32
                    } else {
                        0.0
                    };
                    let drive_info = self.dash_hw.as_ref().and_then(|h| h.drives.first());
                    let drive_frac = drive_info.map(|d| (d.used_percent / 100.0) as f32).unwrap_or(0.0);
                    let drive_free_txt = drive_info
                        .map(|d| format!("{} {} free", d.name, format_bytes(d.free_bytes)))
                        .unwrap_or_else(|| "Unknown".into());

                    ui.horizontal(|ui| {
                        Self::draw_ring_gauge(
                            ui,
                            "RAM Used",
                            &format!("{:.0}%", ram_frac * 100.0),
                            if ram_frac >= 0.85 { "High" } else { "Healthy" },
                            ram_frac,
                            if ram_frac >= 0.85 { p.warn } else { p.accent },
                            p,
                        );
                        ui.add_space(18.0);
                        Self::draw_ring_gauge(
                            ui,
                            "Safe Tweaks",
                            &format!("{}/{}", self.dash_tweaks_active, self.dash_tweaks_total),
                            "HKCU Active",
                            tweak_frac,
                            p.ok,
                            p,
                        );
                        ui.add_space(18.0);
                        Self::draw_ring_gauge(
                            ui,
                            "Primary Disk",
                            &format!("{:.0}%", drive_frac * 100.0),
                            &drive_free_txt,
                            drive_frac,
                            if drive_frac >= 0.85 { p.warn } else { p.ok },
                            p,
                        );
                    });
                });
                ui.add_space(10.0);

                // Shortcuts (Hone style)
                Self::panel(ui, p, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Shortcuts").size(15.0).strong());
                    ui.add_space(6.0);
                    let tile_w = ((ui.available_width() - 10.0) / 2.0).max(110.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy,
                                egui::Button::new(RichText::new("Scan Temp Cleanup").size(13.0))
                                    .fill(p.row_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .rounding(Rounding::same(5.0))
                                    .min_size(Vec2::new(tile_w, 42.0)),
                            )
                            .clicked()
                        {
                            self.page = NavPage::Cleanup;
                            self.trigger_temp_scan(ctx);
                        }
                        if ui
                            .add_enabled(
                                !self.busy,
                                egui::Button::new(RichText::new("Trim Unused RAM").size(13.0))
                                    .fill(p.row_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .rounding(Rounding::same(5.0))
                                    .min_size(Vec2::new(tile_w, 42.0)),
                            )
                            .clicked()
                        {
                            self.confirm = Some(ConfirmModal {
                                title: "Trim Process Working Sets".into(),
                                body: "Calls Windows K32EmptyWorkingSet on accessible user processes to free unused physical RAM.".into(),
                                confirm_label: "Trim RAM".into(),
                                action: ConfirmAction::TrimRam,
                            });
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy,
                                egui::Button::new(RichText::new("Processes & Startup").size(13.0))
                                    .fill(p.row_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .rounding(Rounding::same(5.0))
                                    .min_size(Vec2::new(tile_w, 42.0)),
                            )
                            .clicked()
                        {
                            self.page = NavPage::Processes;
                            if !self.proc_loaded {
                                self.trigger_processes_scan(ctx);
                            }
                        }
                        if ui
                            .add_enabled(
                                true,
                                egui::Button::new(RichText::new("Open Backups Vault").size(13.0))
                                    .fill(p.row_bg)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .rounding(Rounding::same(5.0))
                                    .min_size(Vec2::new(tile_w, 42.0)),
                            )
                            .clicked()
                        {
                            self.page = NavPage::Backups;
                            self.refresh_logs();
                        }
                    });
                });
                ui.add_space(10.0);

                // Gaming Readiness Status
                Self::panel(ui, p, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Readiness Checks").size(14.5).strong());
                    for item in &self.dash_readiness {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&item.name).size(12.5).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (fg, bg) = match item.tone {
                                    ReadinessTone::Ok => (p.ok, p.ok_tint),
                                    ReadinessTone::Warn => (p.warn, p.warn_tint),
                                    ReadinessTone::Info => (p.text_secondary, p.tag_bg),
                                };
                                Self::tag(ui, &item.status, fg, bg, fg);
                            });
                        });
                    }
                });
            });
        });

        ui.add_space(12.0);

        // Hardware Footer Strip (Ashampoo / Ref 1 style)
        if let Some(hw) = &self.dash_hw {
            Self::panel(ui, p, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&hw.windows_version).monospace().size(11.5).strong());
                    ui.label(RichText::new("|").color(p.border));
                    ui.label(RichText::new(&hw.cpu).monospace().size(11.5).color(p.text_secondary));
                    ui.label(RichText::new("|").color(p.border));
                    ui.label(RichText::new(&hw.gpu).monospace().size(11.5).color(p.text_secondary));
                    ui.label(RichText::new("|").color(p.border));
                    ui.label(RichText::new(&hw.ram).monospace().size(11.5).color(p.text_secondary));
                });
            });
        }
    }

    fn render_cleanup(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Temp File Cleanup (Recycle Bin Safe)").size(19.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Self::secondary_btn(ui, "Open Recycle Bin", p, true).clicked() {
                    if let Err(e) = self.services.user_actions.open_recycle_bin() {
                        self.error_banner = e;
                    }
                }
                let can_clean = !self.busy
                    && self
                        .temp_plan
                        .as_ref()
                        .is_some_and(|t| !t.files.is_empty());
                if Self::primary_btn(ui, "Move Previewed to Recycle Bin", p, can_clean).clicked() {
                    if let Some(plan) = &self.temp_plan {
                        self.confirm = Some(ConfirmModal {
                            title: "Confirm Recycle Bin Temp Cleanup".into(),
                            body: format!(
                                "Target root: {}\nEligible files: {}\nPreview size: {}\n\nEach file is sent individually via Windows Shell SHFileOperationW (FOF_ALLOWUNDO). Locked or denied files are left in place and reported individually; moved files are verified absent afterward.",
                                plan.root,
                                plan.files.len(),
                                format_bytes(plan.bytes)
                            ),
                            confirm_label: "Move to Recycle Bin".into(),
                            action: ConfirmAction::CleanTemp,
                        });
                    }
                }
                if Self::secondary_btn(ui, "Scan Temp", p, !self.busy).clicked() {
                    self.trigger_temp_scan(ctx);
                }
            });
        });
        ui.add_space(8.0);

        Self::panel(ui, p, |ui| {
            ui.label(RichText::new(&self.rb_summary).monospace().size(12.0));
            ui.label(RichText::new(&self.temp_summary).monospace().size(11.5).color(p.text_secondary));
        });
        ui.add_space(8.0);

        if let Some(res) = &self.last_clean_result {
            Self::panel(ui, p, |ui| {
                ui.label(RichText::new("Last Cleanup Execution Report").size(14.5).strong());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    Self::tag(
                        ui,
                        &format!("moved_count: {}", res.moved_count),
                        p.ok,
                        p.ok_tint,
                        p.ok,
                    );
                    Self::tag(
                        ui,
                        &format!("bytes_reclaimed: {}", format_bytes(res.bytes_reclaimed)),
                        p.ok,
                        p.ok_tint,
                        p.ok,
                    );
                    Self::tag(
                        ui,
                        &format!("skipped_count: {}", res.skipped_count),
                        p.text_secondary,
                        p.tag_bg,
                        p.border,
                    );
                    let (fg, bg) = if res.failed_count > 0 {
                        (p.err, p.err_tint)
                    } else {
                        (p.ok, p.ok_tint)
                    };
                    Self::tag(
                        ui,
                        &format!("failed_count: {}", res.failed_count),
                        fg,
                        bg,
                        fg,
                    );
                });
                if !res.errors.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("Per-File Failures ({}):", res.errors.len()))
                            .size(12.5)
                            .strong()
                            .color(p.err),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("cleanup_err_scroll")
                        .max_height(150.0)
                        .show(ui, |ui| {
                            for err in &res.errors {
                                ui.label(RichText::new(err).monospace().size(11.5).color(p.err));
                            }
                        });
                }
            });
            ui.add_space(8.0);
        }

        if let Some(plan) = &self.temp_plan {
            Self::panel(ui, p, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Dry-Run Preview ({} files · {} total, largest first)",
                        plan.entries.len(),
                        format_bytes(plan.bytes)
                    ))
                    .size(14.5)
                    .strong(),
                );
                ui.add_space(6.0);
                if plan.entries.is_empty() {
                    ui.label(
                        RichText::new("No eligible files to move.")
                            .size(12.5)
                            .color(p.text_secondary),
                    );
                } else {
                    for entry in plan.entries.iter().take(120) {
                        ui.horizontal(|ui| {
                            ui.allocate_ui(Vec2::new(88.0, 18.0), |ui| {
                                ui.label(
                                    RichText::new(format_bytes(entry.bytes))
                                        .monospace()
                                        .size(11.5)
                                        .color(p.accent),
                                );
                            });
                            ui.label(
                                RichText::new(&entry.full_path)
                                    .monospace()
                                    .size(11.5)
                                    .color(p.text_primary),
                            );
                        });
                    }
                    if plan.entries.len() > 120 {
                        ui.label(
                            RichText::new(format!(
                                "... {} additional smaller entries omitted from preview list.",
                                plan.entries.len() - 120
                            ))
                            .monospace()
                            .size(11.5)
                            .color(p.text_secondary),
                        );
                    }
                }
            });
        }
    }

    fn render_optimizations(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("System Optimizations").size(19.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_rev = self.tweaks.iter().any(|t| t.can_revert);
                if Self::secondary_btn(ui, "Revert HKCU Backups", p, !self.busy && can_rev).clicked() {
                    self.confirm = Some(ConfirmModal {
                        title: "Revert HKCU Backups & Power Plan".into(),
                        body: "Restore all saved HKCU quick tweaks and saved power scheme back to their original values?".into(),
                        confirm_label: "Revert All".into(),
                        action: ConfirmAction::RevertAllSafe,
                    });
                }
                if Self::secondary_btn(ui, "Apply Gaming/Input Safe", p, !self.busy).clicked() {
                    let pending = self
                        .tweaks
                        .iter()
                        .filter(|t| t.is_balanced_safe && !t.is_optimized)
                        .count();
                    self.confirm = Some(ConfirmModal {
                        title: "Apply Gaming & Input HKCU Tweaks".into(),
                        body: format!(
                            "Applies {pending} remaining HKCU gaming, input, and background tweaks (visual animations/blur untouched, Windows Services excluded). Backed up first."
                        ),
                        confirm_label: "Apply".into(),
                        action: ConfirmAction::BalancedPreset,
                    });
                }
                if Self::primary_btn(ui, "Apply All Safe (HKCU)", p, !self.busy).clicked() {
                    let pending = self.tweaks.iter().filter(|t| !t.is_optimized).count();
                    self.confirm = Some(ConfirmModal {
                        title: "Apply All Safe HKCU Tweaks".into(),
                        body: format!(
                            "Applies {pending} remaining HKCU tweaks + selected options (RAM trim / DNS / desktop power plan). Services & HKLM tweaks are strictly excluded."
                        ),
                        confirm_label: "Apply & Verify".into(),
                        action: ConfirmAction::AutoEsports,
                    });
                }
            });
        });
        ui.add_space(6.0);

        Self::panel(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.auto_power, "Switch Power Plan (desktop AC only)");
                ui.checkbox(&mut self.auto_ram, "Trim Working Sets");
                ui.checkbox(&mut self.auto_dns, "Flush DNS");
                ui.separator();
                ui.label(RichText::new("Search:").size(12.5).color(p.text_secondary));
                ui.add(egui::TextEdit::singleline(&mut self.opt_search).desired_width(190.0));
            });
        });
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            let filters = [
                (OptFilter::All, "All Tweaks"),
                (OptFilter::Standard, "Standard HKCU (14)"),
                (OptFilter::AdminServices, "Services & Kernel (10)"),
                (OptFilter::GpuProfiles, "Per-App GPU Profiles"),
            ];
            for (tab, label) in filters {
                let sel = self.opt_filter == tab;
                let btn = egui::Button::new(
                    RichText::new(label)
                        .size(12.5)
                        .strong()
                        .color(if sel { Color32::WHITE } else { p.text_primary }),
                )
                .fill(if sel { p.accent } else { p.tag_bg })
                .stroke(Stroke::new(1.0_f32, if sel { p.accent } else { p.border }))
                .rounding(Rounding::same(5.0));
                if ui.add(btn).clicked() {
                    self.opt_filter = tab;
                }
            }
        });
        ui.add_space(8.0);

        let q = self.opt_search.trim().to_lowercase();

        // Standard HKCU Tweaks List
        if matches!(self.opt_filter, OptFilter::All | OptFilter::Standard) {
            Self::panel(ui, p, |ui| {
                let active_cnt = self.tweaks.iter().filter(|t| t.is_optimized).count();
                ui.label(
                    RichText::new(format!(
                        "Standard User Tweaks — Live HKCU Readback ({active_cnt}/{} applied)",
                        self.tweaks.len()
                    ))
                    .size(14.5)
                    .strong(),
                );
                ui.add_space(4.0);
                let tweaks_snap: Vec<TweakState> = self
                    .tweaks
                    .iter()
                    .filter(|t| {
                        q.is_empty()
                            || t.name.to_lowercase().contains(&q)
                            || t.category.to_lowercase().contains(&q)
                            || t.target_path.to_lowercase().contains(&q)
                    })
                    .cloned()
                    .collect();
                for t in tweaks_snap {
                    self.render_tweak_row(ui, p, &t);
                }
            });
            ui.add_space(10.0);
        }

        // Advanced / Service HKLM Tweaks List
        if matches!(self.opt_filter, OptFilter::All | OptFilter::AdminServices) {
            Self::panel(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Windows Services & Kernel/MMCSS Tweaks (Manual Only)")
                            .size(14.5)
                            .strong(),
                    );
                    Self::tag(ui, "EXCLUDED FROM AUTO PRESETS", p.warn, p.warn_tint, p.warn);
                });
                ui.label(
                    RichText::new("Disabling services turns off the Windows features listed under 'Disables'. Every tweak reads back live registry/service state after applying.")
                        .size(12.0)
                        .color(p.text_secondary),
                );
                ui.add_space(4.0);
                let adv_snap: Vec<TweakState> = self
                    .advanced_tweaks
                    .iter()
                    .filter(|t| {
                        q.is_empty()
                            || t.name.to_lowercase().contains(&q)
                            || t.category.to_lowercase().contains(&q)
                            || t.target_path.to_lowercase().contains(&q)
                    })
                    .cloned()
                    .collect();
                for a in adv_snap {
                    self.render_tweak_row(ui, p, &a);
                }
            });
            ui.add_space(10.0);
        }

        // Per-App GPU Preferences
        if matches!(self.opt_filter, OptFilter::All | OptFilter::GpuProfiles) {
            Self::panel(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Per-Game DirectX GPU & Fullscreen Compatibility")
                            .size(14.5)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Self::primary_btn(ui, "Add Game .exe", p, !self.busy).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Executable", &["exe"])
                                .pick_file()
                            {
                                let path_str = path.to_string_lossy().into_owned();
                                match self.services.optimizer.set_high_performance_gpu(&path_str) {
                                    Ok(msg) => {
                                        self.success_banner = msg.clone();
                                        self.status = msg;
                                        self.refresh_logs();
                                        self.trigger_optimize_scan(ctx);
                                    }
                                    Err(e) => {
                                        self.error_banner = e;
                                        self.refresh_logs();
                                    }
                                }
                            }
                        }
                    });
                });
                ui.label(
                    RichText::new(r"Target: HKCU\Software\Microsoft\DirectX\UserGpuPreferences + AppCompatFlags\Layers")
                        .monospace()
                        .size(11.5)
                        .color(p.text_secondary),
                );
                let prefs = self.gpu_prefs.clone();
                if prefs.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("No per-app GPU preferences registered.")
                            .size(12.5)
                            .color(p.text_secondary),
                    );
                } else {
                    for g in prefs {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&g.app_name).size(13.0).strong());
                                    Self::tag(ui, &g.preference, p.ok, p.ok_tint, p.ok);
                                });
                                ui.label(
                                    RichText::new(&g.executable_path)
                                        .monospace()
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if Self::secondary_btn(ui, "Remove", p, !self.busy).clicked() {
                                    self.confirm = Some(ConfirmModal {
                                        title: "Remove GPU Preference".into(),
                                        body: format!(
                                            "Delete UserGpuPreferences value for:\n{}",
                                            g.executable_path
                                        ),
                                        confirm_label: "Remove".into(),
                                        action: ConfirmAction::RemoveGpuPref(
                                            g.executable_path.clone(),
                                        ),
                                    });
                                }
                                let fso_lbl = if g.fullscreen_opt_disabled {
                                    "FSO: Off"
                                } else {
                                    "FSO: Default"
                                };
                                if Self::secondary_btn(ui, fso_lbl, p, !self.busy).clicked() {
                                    let next_disable = !g.fullscreen_opt_disabled;
                                    let verb = if next_disable { "Disable" } else { "Restore" };
                                    self.confirm = Some(ConfirmModal {
                                        title: format!("{verb} Fullscreen Optimizations"),
                                        body: format!(
                                            "{verb} DISABLEDXMAXIMIZEDWINDOWEDMODE for:\n{}",
                                            g.executable_path
                                        ),
                                        confirm_label: verb.into(),
                                        action: ConfirmAction::ToggleFso(
                                            g.executable_path.clone(),
                                            next_disable,
                                        ),
                                    });
                                }
                                if Self::primary_btn(ui, "Boost & Launch", p, !self.busy).clicked() {
                                    match self
                                        .services
                                        .optimizer
                                        .boost_and_launch_game(&g.executable_path)
                                    {
                                        Ok(msg) => {
                                            self.success_banner = msg.clone();
                                            self.status = msg;
                                            self.refresh_logs();
                                        }
                                        Err(e) => {
                                            self.error_banner = e;
                                            self.refresh_logs();
                                        }
                                    }
                                }
                            });
                        });
                    }
                }
            });
        }
    }

    fn render_tweak_row(&mut self, ui: &mut egui::Ui, p: &Palette, t: &TweakState) {
        ui.add_space(4.0);
        egui::Frame::none()
            .fill(p.row_bg)
            .stroke(Stroke::new(1.0_f32, p.border))
            .rounding(Rounding::same(5.0))
            .inner_margin(Margin::symmetric(12.0, 9.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            Self::tag(ui, t.category, p.text_secondary, p.tag_bg, p.border);
                            ui.label(RichText::new(t.name).size(13.5).strong());
                            if let Some(ref err) = t.error_note {
                                Self::tag(ui, "ERROR", p.err, p.err_tint, p.err);
                                ui.label(RichText::new(err).monospace().size(11.5).color(p.err));
                            } else if !t.is_available {
                                Self::tag(ui, "UNAVAILABLE", p.text_secondary, p.tag_bg, p.border);
                            } else if t.is_optimized {
                                Self::tag(ui, &t.current_label, p.ok, p.ok_tint, p.ok);
                            } else if t.requires_admin && !self.is_admin {
                                Self::tag(ui, "Requires Admin", p.warn, p.warn_tint, p.warn);
                                Self::tag(ui, &t.current_label, p.text_secondary, p.tag_bg, p.border);
                            } else {
                                Self::tag(ui, &t.current_label, p.text_secondary, p.tag_bg, p.border);
                            }
                        });
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(t.description)
                                .size(12.5)
                                .color(p.text_primary),
                        );
                        if !t.downside.is_empty() {
                            ui.label(
                                RichText::new(format!("Trade-off / Disables: {}", t.downside))
                                    .size(11.5)
                                    .color(p.text_secondary),
                            );
                        }
                        ui.label(
                            RichText::new(t.target_path)
                                .monospace()
                                .size(11.0)
                                .color(p.text_secondary),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if t.is_advanced {
                            if t.can_revert
                                && Self::secondary_btn(ui, "Revert", p, !self.busy && t.is_available)
                                    .clicked()
                            {
                                self.confirm = Some(ConfirmModal {
                                    title: format!("Revert {}", t.name),
                                    body: format!(
                                        "Target: {}\n\nRestores saved pre-change value and reads back live state to verify.",
                                        t.target_path
                                    ),
                                    confirm_label: "Revert".into(),
                                    action: ConfirmAction::RevertAdvancedTweak(t.id.into()),
                                });
                            }
                            let can_toggle = !self.busy && t.is_available && (!t.is_optimized || t.can_revert);
                            if Self::toggle_switch(ui, t.is_optimized, p, can_toggle).clicked() {
                                if t.is_optimized {
                                    self.confirm = Some(ConfirmModal {
                                        title: format!("Revert {}", t.name),
                                        body: format!(
                                            "Target: {}\n\nRestores saved pre-change value and reads back live state to verify.",
                                            t.target_path
                                        ),
                                        confirm_label: "Revert".into(),
                                        action: ConfirmAction::RevertAdvancedTweak(t.id.into()),
                                    });
                                } else {
                                    self.confirm = Some(ConfirmModal {
                                        title: format!("Apply {}", t.name),
                                        body: format!(
                                            "Target: {}\n\nImproves: {}\nDisables: {}",
                                            t.target_path, t.benefit, t.downside
                                        ),
                                        confirm_label: "Apply & Verify".into(),
                                        action: ConfirmAction::ApplyAdvancedTweak(t.id.into()),
                                    });
                                }
                            }
                        } else {
                            if t.is_optimized
                                && t.can_revert
                                && Self::secondary_btn(ui, "Revert", p, !self.busy).clicked()
                            {
                                self.confirm = Some(ConfirmModal {
                                    title: format!("Revert {}", t.name),
                                    body: format!(
                                        "Target: {}\n\nRestores saved original registry/SPI value and verifies.",
                                        t.target_path
                                    ),
                                    confirm_label: "Revert".into(),
                                    action: ConfirmAction::RevertQuickTweak(t.id.into()),
                                });
                            }
                            let can_toggle = !self.busy && (!t.is_optimized || t.can_revert);
                            if Self::toggle_switch(ui, t.is_optimized, p, can_toggle).clicked() {
                                if t.is_optimized {
                                    self.confirm = Some(ConfirmModal {
                                        title: format!("Revert {}", t.name),
                                        body: format!(
                                            "Target: {}\n\nRestores saved original registry/SPI value and verifies.",
                                            t.target_path
                                        ),
                                        confirm_label: "Revert".into(),
                                        action: ConfirmAction::RevertQuickTweak(t.id.into()),
                                    });
                                } else {
                                    self.confirm = Some(ConfirmModal {
                                        title: format!("Apply {}", t.name),
                                        body: format!(
                                            "Target: {}\n\nImproves: {}\nTrade-off: {}\n\nOriginal value is backed up before writing.",
                                            t.target_path, t.benefit, t.downside
                                        ),
                                        confirm_label: "Apply & Verify".into(),
                                        action: ConfirmAction::ApplyQuickTweak(t.id.into()),
                                    });
                                }
                            }
                        }
                    });
                });
            });
    }

    fn render_processes(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Processes, Memory, Startup & Packages")
                    .size(19.0)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Self::secondary_btn(ui, "Task Manager", p, true).clicked() {
                    if let Err(e) = self.services.user_actions.open_task_manager() {
                        self.error_banner = e;
                    }
                }
                if Self::secondary_btn(ui, "Windows Startup", p, true).clicked() {
                    if let Err(e) = SettingsLinks::open(SettingsLinks::STARTUP) {
                        self.error_banner = e;
                    }
                }
                if Self::primary_btn(ui, "Rescan Processes", p, !self.busy).clicked() {
                    self.trigger_processes_scan(ctx);
                }
            });
        });
        ui.add_space(8.0);

        Self::panel(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Physical Memory & Working Set Trimmer").size(14.5).strong());
                    ui.label(RichText::new(&self.ram_summary).monospace().size(12.0));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if Self::primary_btn(ui, "Trim Working Sets", p, !self.busy).clicked() {
                        self.confirm = Some(ConfirmModal {
                            title: "Trim Process Working Sets".into(),
                            body: "Calls K32EmptyWorkingSet on accessible user-session processes (skipping critical Windows/security processes). No processes are terminated.".into(),
                            confirm_label: "Trim RAM".into(),
                            action: ConfirmAction::TrimRam,
                        });
                    }
                });
            });
            ui.add_space(6.0);
            ui.add(
                egui::ProgressBar::new((self.ram_pct / 100.0) as f32)
                    .desired_height(8.0)
                    .fill(p.accent),
            );
        });
        ui.add_space(10.0);

        Self::panel(ui, p, |ui| {
            ui.label(
                RichText::new(format!(
                    "Open Session Windows ({}) — Graceful WM_CLOSE Only",
                    self.bg_apps.len()
                ))
                .size(14.5)
                .strong(),
            );
            let apps_snap = self.bg_apps.clone();
            if apps_snap.is_empty() {
                ui.label(
                    RichText::new("No non-system visible windows listed.")
                        .size(12.5)
                        .color(p.text_secondary),
                );
            } else {
                for a in apps_snap {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.allocate_ui(Vec2::new(76.0, 18.0), |ui| {
                            ui.label(
                                RichText::new(format!("PID {}", a.process_id))
                                    .monospace()
                                    .size(11.5)
                                    .color(p.text_secondary),
                            );
                        });
                        ui.allocate_ui(Vec2::new(86.0, 18.0), |ui| {
                            ui.label(
                                RichText::new(format!("{:.1} MB", a.memory_mb))
                                    .monospace()
                                    .size(11.5)
                                    .color(p.accent),
                            );
                        });
                        ui.label(RichText::new(&a.process_name).size(13.0).strong());
                        ui.label(
                            RichText::new(format!("— {}", a.window_title))
                                .size(12.5)
                                .color(p.text_secondary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Self::secondary_btn(ui, "Close (WM_CLOSE)", p, !self.busy).clicked() {
                                self.confirm = Some(ConfirmModal {
                                    title: "Send Graceful Close (WM_CLOSE)".into(),
                                    body: format!(
                                        "Send WM_CLOSE to {} (PID {}, window '{}')?\n\nUnsaved documents will prompt cleanly; process is never force-killed.",
                                        a.process_name, a.process_id, a.window_title
                                    ),
                                    confirm_label: "Send WM_CLOSE".into(),
                                    action: ConfirmAction::CloseWindow(a),
                                });
                            }
                        });
                    });
                }
            }
        });
        ui.add_space(10.0);

        Self::panel(ui, p, |ui| {
            ui.label(
                RichText::new(format!("Startup Entries ({})", self.startup_entries.len()))
                    .size(14.5)
                    .strong(),
            );
            for err in &self.startup_errors {
                ui.label(RichText::new(err).monospace().size(11.5).color(p.err));
            }
            let startup_snap = self.startup_entries.clone();
            for s in startup_snap {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&s.name).size(13.0).strong());
                            if s.is_enabled {
                                Self::tag(ui, "Enabled", p.ok, p.ok_tint, p.ok);
                            } else {
                                Self::tag(ui, "Disabled", p.warn, p.warn_tint, p.warn);
                            }
                            Self::tag(ui, &s.source, p.text_secondary, p.tag_bg, p.border);
                        });
                        ui.label(
                            RichText::new(&s.command)
                                .monospace()
                                .size(11.5)
                                .color(p.text_secondary),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_t = !self.busy && s.can_toggle;
                        if Self::toggle_switch(ui, s.is_enabled, p, can_t).clicked() {
                            let enable = !s.is_enabled;
                            let verb = if enable { "Enable" } else { "Disable" };
                            self.confirm = Some(ConfirmModal {
                                title: format!("{verb} Startup Entry"),
                                body: format!(
                                    "{verb} '{}' in HKCU\\...\\StartupApproved\\Run and verify written bytes?",
                                    s.name
                                ),
                                confirm_label: verb.into(),
                                action: ConfirmAction::ToggleStartup(s, enable),
                            });
                        }
                    });
                });
            }
        });
        ui.add_space(10.0);

        Self::panel(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Optional Store Packages (Protected Store/Xbox/Drivers Excluded)")
                        .size(14.5)
                        .strong(),
                );
                let selected_count = self.bloat_items.iter().filter(|(_, s)| *s).count();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if Self::primary_btn(
                        ui,
                        &format!("Remove Selected ({selected_count})"),
                        p,
                        !self.busy && selected_count > 0,
                    )
                    .clicked()
                    {
                        let chosen: Vec<_> = self
                            .bloat_items
                            .iter()
                            .filter(|(_, s)| *s)
                            .map(|(c, _)| c.clone())
                            .collect();
                        let names = chosen
                            .iter()
                            .map(|c| format!("• {} ({})", c.display_name, c.full_name))
                            .collect::<Vec<_>>()
                            .join("\n");
                        self.confirm = Some(ConfirmModal {
                            title: "Remove Optional Store Packages".into(),
                            body: format!("Run Remove-AppxPackage for:\n{names}"),
                            confirm_label: "Uninstall".into(),
                            action: ConfirmAction::RemoveBloat(chosen),
                        });
                    }
                    if Self::secondary_btn(ui, "Select All", p, !self.bloat_items.is_empty())
                        .clicked()
                    {
                        for (_, sel) in &mut self.bloat_items {
                            *sel = true;
                        }
                    }
                });
            });
            if !self.bloat_error.is_empty() {
                ui.label(
                    RichText::new(format!("Appx scan error: {}", self.bloat_error))
                        .monospace()
                        .size(11.5)
                        .color(p.err),
                );
            } else if self.bloat_items.is_empty() && self.proc_loaded {
                ui.label(
                    RichText::new("No optional preinstalled Store packages matched.")
                        .size(12.5)
                        .color(p.ok),
                );
            } else {
                for (cand, sel) in &mut self.bloat_items {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(
                            sel,
                            RichText::new(format!("{} [{}]", cand.display_name, cand.category))
                                .size(13.0)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(&cand.reason)
                                .size(12.0)
                                .color(p.text_secondary),
                        );
                    });
                }
            }
        });
        ui.add_space(10.0);

        Self::panel(ui, p, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Installed Software Registry Index ({})",
                        self.installed_apps.len()
                    ))
                    .size(14.5)
                    .strong(),
                );
                ui.separator();
                ui.add(egui::TextEdit::singleline(&mut self.app_search).desired_width(210.0));
                for (f, lbl) in [
                    (None, "All"),
                    (Some(AppKind::Optional), "Optional"),
                    (Some(AppKind::DriverOrOem), "Drivers/OEM"),
                    (Some(AppKind::Security), "Security"),
                ] {
                    if ui
                        .selectable_label(self.app_filter == f, RichText::new(lbl).size(12.5))
                        .clicked()
                    {
                        self.app_filter = f;
                    }
                }
            });
            let q = self.app_search.trim().to_lowercase();
            let filtered: Vec<_> = self
                .installed_apps
                .iter()
                .filter(|a| {
                    self.app_filter.is_none_or(|k| a.kind == k)
                        && (q.is_empty()
                            || a.name.to_lowercase().contains(&q)
                            || a.publisher.to_lowercase().contains(&q))
                })
                .take(120)
                .collect();
            for a in filtered {
                ui.separator();
                ui.horizontal(|ui| {
                    Self::tag(ui, a.kind.label(), p.text_secondary, p.tag_bg, p.border);
                    ui.label(RichText::new(&a.name).size(12.5).strong());
                    ui.label(
                        RichText::new(format!("{} {}", a.publisher, a.version))
                            .monospace()
                            .size(11.5)
                            .color(p.text_secondary),
                    );
                });
            }
        });
    }

    fn render_power_net(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Power Schemes & Network Diagnostics").size(19.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Self::secondary_btn(ui, "Refresh", p, !self.busy).clicked() {
                    self.trigger_power_net_scan(ctx);
                }
            });
        });
        ui.add_space(8.0);

        if let Some(ov) = &self.power_overview.clone() {
            Self::panel(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format!("Active Power Plan: {}", ov.active_name))
                                .size(14.5)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("GUID: {} | {}", ov.active_guid, ov.restore_description))
                                .monospace()
                                .size(11.5)
                                .color(p.text_secondary),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Self::secondary_btn(
                            ui,
                            "Restore Previous Plan",
                            p,
                            !self.busy && ov.can_restore,
                        )
                        .clicked()
                        {
                            self.confirm = Some(ConfirmModal {
                                title: "Restore Previous Power Plan".into(),
                                body: ov.restore_description.clone(),
                                confirm_label: "Restore".into(),
                                action: ConfirmAction::RestorePower,
                            });
                        }
                    });
                });

                for plan in &ov.plans {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&plan.name).size(13.5).strong());
                                if plan.is_active {
                                    Self::tag(ui, "ACTIVE", p.ok, p.ok_tint, p.ok);
                                }
                                if !plan.block_reason.is_empty() && !plan.is_active {
                                    Self::tag(ui, "LOCKED", p.warn, p.warn_tint, p.warn);
                                }
                            });
                            ui.label(
                                RichText::new(&plan.guid)
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text_secondary),
                            );
                            ui.label(RichText::new(&plan.benefit).size(12.5));
                            if !plan.block_reason.is_empty() {
                                ui.label(
                                    RichText::new(&plan.block_reason)
                                        .size(12.0)
                                        .color(p.warn),
                                );
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Self::primary_btn(
                                ui,
                                "Activate",
                                p,
                                !self.busy && plan.can_apply,
                            )
                            .clicked()
                            {
                                self.confirm = Some(ConfirmModal {
                                    title: format!("Activate {}", plan.name),
                                    body: format!(
                                        "Target GUID: {}\nFrom: {}\n\nPrevious plan GUID is logged so you can restore anytime.",
                                        plan.guid, ov.active_name
                                    ),
                                    confirm_label: "Activate".into(),
                                    action: ConfirmAction::SwitchPower(plan.guid.clone()),
                                });
                            }
                        });
                    });
                }
            });
            ui.add_space(10.0);
        }

        Self::panel(ui, p, |ui| {
            ui.label(RichText::new("Network Adapter & DNS Latency").size(14.5).strong());
            ui.label(RichText::new(&self.net_summary).size(12.5).color(p.text_secondary));
            ui.label(RichText::new(&self.ping_headline).monospace().size(12.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if Self::secondary_btn(
                    ui,
                    "Ping 1.1.1.1 / 8.8.8.8 / 9.9.9.9",
                    p,
                    !self.busy,
                )
                .clicked()
                {
                    self.trigger_dns_bench(ctx);
                }
                if Self::primary_btn(ui, "Flush DNS Cache", p, !self.busy).clicked() {
                    self.confirm = Some(ConfirmModal {
                        title: "Flush Windows DNS Resolver Cache".into(),
                        body: "Command: ipconfig.exe /flushdns".into(),
                        confirm_label: "Run".into(),
                        action: ConfirmAction::FlushDns,
                    });
                }
            });
            for d in &self.dns_results {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.allocate_ui(Vec2::new(140.0, 20.0), |ui| {
                        ui.label(RichText::new(&d.provider).size(13.0).strong());
                    });
                    ui.allocate_ui(Vec2::new(100.0, 20.0), |ui| {
                        ui.label(RichText::new(&d.ip).monospace().size(12.0).color(p.text_secondary));
                    });
                    ui.label(RichText::new(&d.status).monospace().size(12.0).color(p.ok));
                });
            }
        });
        ui.add_space(10.0);

        Self::panel(ui, p, |ui| {
            ui.label(RichText::new("Windows Settings Deep Links").size(14.5).strong());
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (lbl, uri) in [
                    ("Game Mode", SettingsLinks::GAME_MODE),
                    ("Graphics & HAGS", SettingsLinks::GRAPHICS),
                    ("Display", SettingsLinks::DISPLAY),
                    ("Mouse", SettingsLinks::MOUSE),
                    ("Storage Sense", SettingsLinks::STORAGE),
                    ("Power & Sleep", SettingsLinks::POWER),
                ] {
                    if Self::secondary_btn(ui, lbl, p, true).clicked() {
                        if let Err(e) = SettingsLinks::open(uri) {
                            self.error_banner = e;
                        }
                    }
                }
            });
        });
    }

    fn render_backups(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        ui.label(RichText::new("Saved State Backups & Revert Vault").size(19.0).strong());
        ui.add_space(8.0);

        Self::panel(ui, p, |ui| {
            ui.label(
                RichText::new(format!(
                    "Vault Location: {}",
                    self.services.log.directory_path().display()
                ))
                .monospace()
                .size(12.0),
            );
            ui.label(
                RichText::new(format!(
                    "Standard HKCU backups stored: {} | Advanced HKLM backups stored: {}",
                    self.quick_backup_count, self.adv_backup_count
                ))
                .monospace()
                .size(12.0)
                .color(p.text_secondary),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if Self::primary_btn(
                    ui,
                    "Restore All HKCU Tweaks & Power Plan",
                    p,
                    !self.busy && self.quick_backup_count > 0,
                )
                .clicked()
                {
                    self.confirm = Some(ConfirmModal {
                        title: "Restore All HKCU Backups".into(),
                        body: "Restore all saved HKCU registry tweaks and saved power scheme, verifying every restored value?".into(),
                        confirm_label: "Restore All".into(),
                        action: ConfirmAction::RevertAllSafe,
                    });
                }
                if Self::secondary_btn(ui, "Open Vault Folder", p, true).clicked() {
                    let dir = self.services.log.directory_path().clone();
                    if let Err(e) = std::process::Command::new("explorer.exe").arg(dir).spawn() {
                        self.error_banner = format!("Could not open vault folder: {e}");
                    }
                }
                if Self::secondary_btn(ui, "Inspect Live Optimization States", p, !self.busy)
                    .clicked()
                {
                    self.page = NavPage::Optimizations;
                    self.trigger_optimize_scan(ctx);
                }
            });
        });
    }

    fn render_logs_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Action Log ({})", self.logs.len()))
                    .size(19.0)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Self::secondary_btn(ui, "Open Log Folder", p, true).clicked() {
                    let dir = self.services.log.directory_path().clone();
                    if let Err(e) = std::process::Command::new("explorer.exe").arg(dir).spawn() {
                        self.error_banner = format!("Could not open log folder: {e}");
                    }
                }
                if Self::secondary_btn(ui, "Reload", p, true).clicked() {
                    self.refresh_logs();
                }
                ui.add(egui::TextEdit::singleline(&mut self.log_filter).desired_width(210.0));
                ui.label(RichText::new("Filter:").size(12.5).color(p.text_secondary));
            });
        });
        ui.add_space(8.0);

        if !self.log_read_error.is_empty() {
            ui.label(RichText::new(&self.log_read_error).monospace().color(p.err));
        }

        Self::panel(ui, p, |ui| {
            let q = self.log_filter.trim().to_lowercase();
            let items: Vec<_> = self
                .logs
                .iter()
                .filter(|r| {
                    q.is_empty()
                        || r.summary.to_lowercase().contains(&q)
                        || r.detail.to_lowercase().contains(&q)
                        || r.result.to_lowercase().contains(&q)
                        || r.target
                            .as_deref()
                            .is_some_and(|t| t.to_lowercase().contains(&q))
                })
                .collect();
            if items.is_empty() {
                ui.label(
                    RichText::new("No matching action log entries.")
                        .size(12.5)
                        .color(p.text_secondary),
                );
            } else {
                for r in items {
                    ui.separator();
                    let col = match r.result.as_str() {
                        "Succeeded" => p.ok,
                        "Partial" => p.warn,
                        "Failed" => p.err,
                        _ => p.text_secondary,
                    };
                    let target = r.target.as_deref().unwrap_or("-");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&r.utc)
                                .monospace()
                                .size(11.5)
                                .color(p.text_secondary),
                        );
                        Self::tag(ui, &r.result, col, p.row_bg, col);
                        ui.label(RichText::new(&r.summary).size(13.0).strong());
                    });
                    ui.label(
                        RichText::new(format!("Target: {target}"))
                            .monospace()
                            .size(11.5)
                            .color(p.text_secondary),
                    );
                    if !r.detail.is_empty() {
                        ui.label(
                            RichText::new(&r.detail)
                                .monospace()
                                .size(11.5)
                                .color(p.text_primary),
                        );
                    }
                }
            }
        });
    }
}

#[derive(Debug, Clone, Copy)]
enum UserEvent {
    Repaint,
}

struct Runner {
    services: Arc<GameTuneServices>,
    proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    egui_ctx: egui::Context,
    window: Option<Window>,
    egui_state: Option<egui_winit::State>,
    app: Option<GameTuneApp>,
    renderer: SoftRenderer,
}

impl ApplicationHandler<UserEvent> for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut vb = egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([920.0, 640.0])
            .with_title("GameTune — Windows System & Gaming Optimizer");
        if let Some(icon) = load_window_icon() {
            vb = vb.with_icon(Arc::new(icon));
        }
        let Ok(win) = egui_winit::create_window(&self.egui_ctx, event_loop, &vb) else {
            return;
        };
        let state = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &win,
            Some(win.scale_factor() as f32),
            None,
            Some(4096),
        );
        let app = GameTuneApp::new(&self.egui_ctx, self.services.clone());
        let proxy = self.proxy.clone();
        self.egui_ctx.set_request_repaint_callback(move |_info| {
            let _ = proxy.send_event(UserEvent::Repaint);
        });
        win.request_redraw();
        self.window = Some(win);
        self.egui_state = Some(state);
        self.app = Some(app);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        if matches!(event, UserEvent::Repaint) {
            if let Some(win) = &self.window {
                win.request_redraw();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let (Some(win), Some(state), Some(app)) =
            (self.window.as_ref(), self.egui_state.as_mut(), self.app.as_mut())
        else {
            return;
        };

        if matches!(event, WindowEvent::CloseRequested) {
            event_loop.exit();
            return;
        }

        let resp = state.on_window_event(win, &event);
        if resp.repaint {
            win.request_redraw();
        }

        if matches!(event, WindowEvent::RedrawRequested) {
            let raw_input = state.take_egui_input(win);
            let full_output = self.egui_ctx.run(raw_input, |ctx| {
                app.update(ctx);
            });
            let needs_immediate = full_output
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .is_some_and(|v| v.repaint_delay.is_zero());
            state.handle_platform_output(win, full_output.platform_output);
            self.renderer.update_textures(&full_output.textures_delta);
            let ppp = egui_winit::pixels_per_point(&self.egui_ctx, win);
            let clipped = self.egui_ctx.tessellate(full_output.shapes, ppp);
            let clear = Palette::for_mode(app.light_mode).app_bg;
            self.renderer.render(win, &clipped, ppp, clear);
            if needs_immediate {
                win.request_redraw();
            }
        }
    }
}

pub fn run_gui() {
    let services = Arc::new(GameTuneServices::create());
    let Ok(event_loop) = EventLoop::<UserEvent>::with_user_event().build() else {
        return;
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let mut runner = Runner {
        services,
        proxy,
        egui_ctx: egui::Context::default(),
        window: None,
        egui_state: None,
        app: None,
        renderer: SoftRenderer::new(),
    };
    if let Err(e) = event_loop.run_app(&mut runner) {
        eprintln!("Event loop error: {e}");
    }
}

fn load_window_icon() -> Option<egui::IconData> {
    let w = 32usize;
    let mut rgba = vec![0u8; w * w * 4];
    for y in 0..w {
        for x in 0..w {
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * w + x) * 4;
            let in_arc = (dist - 10.5).abs() <= 2.2 && (dy < 4.5);
            let on_arrow = (13..=23).contains(&x)
                && (10..=20).contains(&y)
                && ((dx - 1.0 - (10.0 - dy)).abs() <= 1.8 && dx >= -1.0 && dy <= 5.0);
            if dist <= 14.5 {
                if in_arc || on_arrow {
                    rgba[idx] = 0x22;
                    rgba[idx + 1] = 0xC5;
                    rgba[idx + 2] = 0x5E;
                    rgba[idx + 3] = 255;
                } else {
                    rgba[idx] = 0x11;
                    rgba[idx + 1] = 0x15;
                    rgba[idx + 2] = 0x1D;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }
    Some(egui::IconData {
        rgba,
        width: w as u32,
        height: w as u32,
    })
}

pub fn handle_advanced_cli_if_present() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && args[1] == "--advanced" {
        Some(AdvancedTweaksClient::execute_elevated_from_cli(&args))
    } else {
        None
    }
}
