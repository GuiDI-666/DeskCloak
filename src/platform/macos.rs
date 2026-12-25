use super::{
    capabilities_for_env, EngineCommand, EngineStatus, MonitorInfo, OsEnvironment, PlatformKind,
    TrayEvent,
};
use crate::model::{AppConfig, ItemKind, ScenePreset};
use crate::renderer::DesktopRenderer;
use chrono::{Local, Timelike};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGGetActiveDisplayList(max_displays: u32, active_displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGDisplayPixelsWide(display: u32) -> usize;
    fn CGDisplayPixelsHigh(display: u32) -> usize;
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const std::ffi::c_char) -> *mut c_void;
    fn sel_registerName(name: *const std::ffi::c_char) -> *mut c_void;
    fn objc_msgSend();
}

pub struct SingleInstanceGuard {
    _lock_file: File,
    lock_path: PathBuf,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

pub fn init_process_dpi_awareness() {
    // macOS Retina DPI 由 AppKit / winit 原生管理
}

pub fn detect_os_environment() -> OsEnvironment {
    let ver = Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "macOS".into());
    let build = Command::new("sw_vers")
        .arg("-buildVersion")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let os_name = if build.is_empty() {
        format!("macOS {ver}")
    } else {
        format!("macOS {ver} ({build})")
    };
    OsEnvironment {
        platform: PlatformKind::MacOs,
        os_name,
        os_version: ver,
        windows_build: None,
        linux_session: None,
        desktop_env: "Aqua / WindowServer".into(),
    }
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

/// 通过 AppKit NSApplication.windows 对所有应用窗口设置 NSWindowSharingNone / ReadOnly
#[allow(clippy::missing_transmute_annotations)]
pub fn set_window_capture_excluded(_hwnd: isize, excluded: bool) -> bool {
    unsafe {
        let ns_app_cls = objc_getClass(c"NSApplication".as_ptr());
        if ns_app_cls.is_null() {
            return false;
        }
        let sel_shared = sel_registerName(c"sharedApplication".as_ptr());
        let sel_windows = sel_registerName(c"windows".as_ptr());
        let sel_count = sel_registerName(c"count".as_ptr());
        let sel_obj_at = sel_registerName(c"objectAtIndex:".as_ptr());
        let sel_set_sharing = sel_registerName(c"setSharingType:".as_ptr());

        let msg_ptr: extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let msg_usize: extern "C" fn(*mut c_void, *mut c_void) -> usize =
            std::mem::transmute(objc_msgSend as *const ());
        let msg_obj_at: extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void =
            std::mem::transmute(objc_msgSend as *const ());
        let msg_set_u64: extern "C" fn(*mut c_void, *mut c_void, u64) =
            std::mem::transmute(objc_msgSend as *const ());

        let app = msg_ptr(ns_app_cls, sel_shared);
        if app.is_null() {
            return false;
        }
        let windows = msg_ptr(app, sel_windows);
        if windows.is_null() {
            return false;
        }
        let count = msg_usize(windows, sel_count);
        // NSWindowSharingNone = 0, NSWindowSharingReadOnly = 1
        let sharing_type: u64 = if excluded { 0 } else { 1 };
        for i in 0..count {
            let win = msg_obj_at(windows, sel_obj_at, i);
            if !win.is_null() {
                msg_set_u64(win, sel_set_sharing, sharing_type);
            }
        }
        count > 0
    }
}

pub fn is_window_visible(_hwnd: isize) -> bool {
    true
}

pub fn apply_window_titlebar_theme(_hwnd: isize, _dark: bool) {}

pub fn capture_window_rgba(_hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
    None
}

pub fn find_editor_hwnd() -> Option<isize> {
    Some(1)
}

pub fn bring_editor_to_foreground_on_ui_thread(_hwnd: isize) {}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    unsafe {
        let main_id = CGMainDisplayID();
        let mut ids = [0u32; 16];
        let mut count = 0u32;
        if CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) != 0 || count == 0
        {
            return vec![default_monitor()];
        }
        let mut list = Vec::with_capacity(count as usize);
        for (i, &did) in ids[..count as usize].iter().enumerate() {
            let bounds = CGDisplayBounds(did);
            let pw = CGDisplayPixelsWide(did).max(1) as i32;
            let ph = CGDisplayPixelsHigh(did).max(1) as i32;
            let primary = did == main_id;
            let idx = i + 1;
            list.push(MonitorInfo {
                device_name: format!("CGDisplay-{did}"),
                display_label: if primary {
                    format!("主显示器 {idx} ({pw}×{ph})")
                } else {
                    format!("副显示器 {idx} ({pw}×{ph})")
                },
                primary,
                left: bounds.origin.x.round() as i32,
                top: bounds.origin.y.round() as i32,
                width: pw,
                height: ph,
                work_left: bounds.origin.x.round() as i32,
                work_top: bounds.origin.y.round() as i32 + 28,
                work_width: pw,
                work_height: (ph - 84).max(240),
            });
        }
        list.sort_by_key(|m| (!m.primary, m.left, m.top));
        list
    }
}

fn default_monitor() -> MonitorInfo {
    MonitorInfo {
        device_name: "CGDisplay-Main".into(),
        display_label: "主显示器 1 (1920×1080)".into(),
        primary: true,
        left: 0,
        top: 0,
        width: 1920,
        height: 1080,
        work_left: 0,
        work_top: 28,
        work_width: 1920,
        work_height: 1000,
    }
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
            desktop_icon_grid_px: (84, 104),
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
    let mut last_sec = 99u32;
    let mut last_min = 99u32;

    let render_once = |renderer: &mut DesktopRenderer, cfg: &AppConfig, status: &Arc<Mutex<EngineStatus>>| {
        let mons = enumerate_monitors();
        let (w, h) = mons
            .first()
            .map(|m| (m.width.clamp(640, 3840) as u32, m.height.clamp(360, 2160) as u32))
            .unwrap_or((1920, 1080));
        if cfg.enabled && cfg.sync_live_png {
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
    let mut last_scene: Option<ScenePreset> = Some(cfg.active_scene().clone());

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
