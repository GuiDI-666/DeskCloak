use super::{
    capabilities_for_env, parse_xrandr_monitors, EngineCommand, EngineStatus, LinuxSessionKind,
    MonitorInfo, OsEnvironment, PlatformKind, TrayEvent,
};
use crate::model::{AppConfig, ItemKind, ScenePreset};
use crate::renderer::DesktopRenderer;
use chrono::{Local, Timelike};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

pub struct SingleInstanceGuard {
    _lock_file: File,
    lock_path: PathBuf,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

pub fn init_process_dpi_awareness() {}

pub fn detect_os_environment() -> OsEnvironment {
    let session_raw = std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let linux_session = if session_raw.contains("wayland")
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
    {
        LinuxSessionKind::Wayland
    } else if session_raw.contains("x11") || std::env::var_os("DISPLAY").is_some() {
        LinuxSessionKind::X11
    } else {
        LinuxSessionKind::Unknown
    };

    let desktop_env = std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("DESKTOP_SESSION"))
        .unwrap_or_else(|_| "Desktop".into());

    let pretty = read_linux_pretty_name().unwrap_or_else(|| "Linux".into());
    let kernel = Command::new("uname")
        .arg("-r")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    OsEnvironment {
        platform: PlatformKind::Linux,
        os_name: format!("{pretty} ({})", linux_session.label()),
        os_version: kernel,
        windows_build: None,
        linux_session: Some(linux_session),
        desktop_env,
    }
}

fn read_linux_pretty_name() -> Option<String> {
    let text = std::fs::read_to_string("/etc/os-release").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
            return Some(rest.trim().trim_matches('"').to_string());
        }
    }
    None
}

pub fn acquire_single_instance_or_activate() -> Option<SingleInstanceGuard> {
    let lock_path = AppConfig::config_dir().join("deskcloak.pid");
    let _ = std::fs::create_dir_all(AppConfig::config_dir());
    if let Ok(mut f) = OpenOptions::new().write(true).create(true).truncate(true).open(&lock_path) {
        let _ = writeln!(f, "{}", std::process::id());
        Some(SingleInstanceGuard {
            _lock_file: f,
            lock_path,
        })
    } else {
        None
    }
}

pub fn set_window_capture_excluded(_hwnd: isize, _excluded: bool) -> bool {
    false
}

pub fn is_window_visible(_hwnd: isize) -> bool {
    true
}

pub fn apply_window_titlebar_theme(_hwnd: isize, _dark: bool) {}

pub fn capture_window_rgba(_hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
    None
}

pub fn find_editor_hwnd() -> Option<isize> {
    None
}

pub fn bring_editor_to_foreground_on_ui_thread(_hwnd: isize) {}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    if let Ok(out) = Command::new("xrandr").arg("--query").output() {
        if out.status.success() {
            if let Ok(text) = String::from_utf8(out.stdout) {
                let parsed = parse_xrandr_monitors(&text);
                if !parsed.is_empty() {
                    return parsed;
                }
            }
        }
    }
    vec![MonitorInfo {
        device_name: "Display-1".into(),
        display_label: "主显示器 1 (1920×1080)".into(),
        primary: true,
        left: 0,
        top: 0,
        width: 1920,
        height: 1080,
        work_left: 0,
        work_top: 0,
        work_width: 1920,
        work_height: 1040,
    }]
}

pub fn capture_monitor_as_recorder(mon: &MonitorInfo) -> Option<(u32, u32, Vec<u8>)> {
    let live = AppConfig::config_dir().join("live_fake_desktop.png");
    let img = image::open(&live).ok()?;
    let target_w = (mon.width as u32).min(960);
    let target_h = ((mon.height as f32 / mon.width.max(1) as f32) * target_w as f32)
        .round()
        .max(60.0) as u32;
    let resized = img.resize_exact(target_w, target_h, image::imageops::FilterType::Triangle);
    let rgba = resized.to_rgba8();
    Some((target_w, target_h, rgba.into_raw()))
}

pub struct OverlayEngineHandle {
    cmd_tx: mpsc::Sender<EngineCommand>,
    tray_rx: mpsc::Receiver<TrayEvent>,
    force_quit: Arc<AtomicBool>,
    status: Arc<Mutex<EngineStatus>>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl OverlayEngineHandle {
    pub fn start(initial_config: AppConfig, shared_font: Option<Arc<Vec<u8>>>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>();
        let (_tray_tx, tray_rx) = mpsc::channel::<TrayEvent>();
        let force_quit = Arc::new(AtomicBool::new(false));
        let os_env = detect_os_environment();
        let capabilities = capabilities_for_env(&os_env);
        let status = Arc::new(Mutex::new(EngineStatus {
            monitors: enumerate_monitors(),
            active_overlay_count: 0,
            desktop_detected: true,
            desktop_desc: format!("{} · 独立投影与 PNG 实时联动就绪", os_env.os_name),
            desktop_icon_grid_px: (80, 100),
            os_env,
            capabilities,
            live_png_path: Some(
                AppConfig::config_dir()
                    .join("live_fake_desktop.png")
                    .to_string_lossy()
                    .to_string(),
            ),
            hotkeys_registered: false,
        }));

        let status_clone = status.clone();
        let join_handle = thread::spawn(move || {
            run_live_render_loop(initial_config, shared_font, cmd_rx, status_clone);
        });

        Self {
            cmd_tx,
            tray_rx,
            force_quit,
            status,
            join_handle: Some(join_handle),
        }
    }

    pub fn is_force_quit_requested(&self) -> bool {
        self.force_quit.load(Ordering::SeqCst)
    }

    pub fn bind_ui(&self, _hwnd: isize, _ctx: egui::Context) {}

    pub fn apply_config(&self, cfg: AppConfig) {
        let _ = self.cmd_tx.send(EngineCommand::ApplyConfig(cfg));
    }

    pub fn poll_tray_events(&self) -> Vec<TrayEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.tray_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn status(&self) -> EngineStatus {
        self.status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(EngineCommand::Shutdown);
        if let Some(jh) = self.join_handle.take() {
            let _ = jh.join();
        }
    }
}

impl Drop for OverlayEngineHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_live_render_loop(
    mut cfg: AppConfig,
    shared_font: Option<Arc<Vec<u8>>>,
    cmd_rx: mpsc::Receiver<EngineCommand>,
    status: Arc<Mutex<EngineStatus>>,
) {
    let mut renderer = DesktopRenderer::new(shared_font);
    let mut last_scene: Option<ScenePreset> = None;
    let mut last_sec = 99u32;
    let mut last_min = 99u32;

    let render_once = |renderer: &mut DesktopRenderer, cfg: &AppConfig, status: &Arc<Mutex<EngineStatus>>| {
        let mons = enumerate_monitors();
        let (w, h) = mons
            .first()
            .map(|m| (m.width.clamp(640, 3840) as u32, m.height.clamp(360, 2160) as u32))
            .unwrap_or((1920, 1080));
        if cfg.enabled {
            let pm = renderer.render_scene(cfg.active_scene(), w, h);
            let rgba = DesktopRenderer::pixmap_to_rgba(&pm);
            let out_path = AppConfig::config_dir().join("live_fake_desktop.png");
            let _ = std::fs::create_dir_all(AppConfig::config_dir());
            if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
                let tmp = out_path.with_extension("png.tmp");
                if img.save(&tmp).is_ok() && std::fs::rename(&tmp, &out_path).is_err() {
                    let _ = img.save(&out_path);
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }
        if let Ok(mut st) = status.lock() {
            st.monitors = mons;
            st.active_overlay_count = if cfg.enabled { 1 } else { 0 };
        }
    };

    render_once(&mut renderer, &cfg, &status);
    last_scene = Some(cfg.active_scene().clone());

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(800)) {
            Ok(EngineCommand::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(EngineCommand::ApplyConfig(new_cfg)) => {
                cfg = new_cfg;
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        EngineCommand::ApplyConfig(c) => cfg = c,
                        EngineCommand::Shutdown => return,
                    }
                }
                let sc = cfg.active_scene().clone();
                if last_scene.as_ref() != Some(&sc) || cfg.enabled {
                    render_once(&mut renderer, &cfg, &status);
                    last_scene = Some(sc);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !cfg.enabled {
                    continue;
                }
                let mut has_clock = false;
                let mut has_sec = false;
                for it in &cfg.active_scene().items {
                    if !it.visible {
                        continue;
                    }
                    if let ItemKind::ClockWidget { show_seconds, .. } = it.kind {
                        has_clock = true;
                        has_sec |= show_seconds;
                    }
                }
                if has_clock {
                    let now = Local::now();
                    let need = if has_sec {
                        now.second() != last_sec
                    } else {
                        now.minute() != last_min
                    };
                    if need {
                        last_sec = now.second();
                        last_min = now.minute();
                        render_once(&mut renderer, &cfg, &status);
                    }
                }
            }
        }
    }
}
