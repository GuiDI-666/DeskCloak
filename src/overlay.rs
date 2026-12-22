use crate::model::{AppConfig, ItemKind, LocalViewMode, ScenePreset};
use crate::renderer::DesktopRenderer;
use crate::win_icon::{create_tray_hicon, to_wide_null};
use chrono::{Local, Timelike};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use windows_sys::Win32::Foundation::{GetLastError, BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWMWA_USE_IMMERSIVE_DARK_MODE, DWM_THUMBNAIL_PROPERTIES,
    DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_SOURCECLIENTAREAONLY,
    DWM_TNP_VISIBLE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DeleteDC,
    DeleteObject, EndPaint, EnumDisplayMonitors, FillRect, GetDC, GetMonitorInfoW, InvalidateRect,
    ReleaseDC, SelectObject, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HBITMAP, HBRUSH, HDC, HMONITOR, MONITORINFOEXW, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW, GetClassNameW,
    GetCursorPos, GetMessageW, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, KillTimer, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage,
    EVENT_SYSTEM_FOREGROUND, GWLP_USERDATA, GW_HWNDNEXT, GW_HWNDPREV, HICON, HWND_BOTTOM,
    LWA_ALPHA, LWA_COLORKEY, MA_NOACTIVATE, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE,
    SW_SHOW, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_PAINT, WM_RBUTTONUP,
    WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const TRAY_HOST_CLASS: &str = "DeskCloak_TrayHostWnd_v1";
const FAKE_WND_CLASS: &str = "DeskCloak_FakeDesktopWnd_v1";
const MIRROR_WND_CLASS: &str = "DeskCloak_MirrorDesktopWnd_v1";

const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_ENGINE_CMD: u32 = WM_APP + 2;
const WM_SHOW_EDITOR_EXTERNAL: u32 = WM_APP + 3;

const TIMER_GUARD_ID: usize = 101;
const TIMER_CLOCK_ID: usize = 102;

const CMD_OPEN_UI: u32 = 1001;
const CMD_TOGGLE_ENABLED: u32 = 1002;
const CMD_VIEW_FULL_REAL: u32 = 1003;
const CMD_VIEW_ICONS_OVER_FAKE: u32 = 1004;
const CMD_QUIT: u32 = 1005;
const CMD_PRESET_BASE: u32 = 2000;

/// 用于透明透视真图标模式的罕见色键（BGR = 0x00FE00FE 洋红，绝不与普通窗口冲突）
const MIRROR_COLORKEY: u32 = 0x00FE00FE;

#[derive(Debug, Clone)]
pub struct MonitorInfo {
    pub device_name: String,
    pub display_label: String,
    pub primary: bool,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub work_left: i32,
    pub work_top: i32,
    pub work_width: i32,
    pub work_height: i32,
}

/// 引擎与前端 UI 共享状态快照
#[derive(Debug, Clone)]
pub struct EngineStatus {
    pub monitors: Vec<MonitorInfo>,
    pub active_overlay_count: usize,
    pub desktop_detected: bool,
    pub desktop_desc: String,
    /// 从本机真实桌面 SysListView32 读到的原生图标网格像素间距 (cx, cy)，默认 (76, 100)
    pub desktop_icon_grid_px: (i32, i32),
}

impl Default for EngineStatus {
    fn default() -> Self {
        Self {
            monitors: Vec::new(),
            active_overlay_count: 0,
            desktop_detected: false,
            desktop_desc: String::new(),
            desktop_icon_grid_px: (76, 100),
        }
    }
}

/// 后台托盘向 UI 发出的回调事件
#[derive(Debug, Clone)]
pub enum TrayEvent {
    ShowEditor,
    SetEnabled(bool),
    SetLocalViewMode(LocalViewMode),
    SwitchScene(String),
    QuitApp,
}

/// UI 发往后台引擎的指令
pub enum EngineCommand {
    ApplyConfig(AppConfig),
    Shutdown,
}

/// 单实例检测：如果已有 DeskCloak 实例运行，自动唤起它的编辑器窗口并返回 None
pub fn acquire_single_instance_or_activate() -> Option<isize> {
    unsafe {
        let name = to_wide_null("Local\\DeskCloak_SingleInstance_Mutex_v1");
        let h = CreateMutexW(null(), 1, name.as_ptr());
        if h.is_null() {
            return None;
        }
        // ERROR_ALREADY_EXISTS = 183
        if GetLastError() == 183 {
            let cls = to_wide_null(TRAY_HOST_CLASS);
            let existing = FindWindowW(cls.as_ptr(), null());
            if !existing.is_null() {
                PostMessageW(existing, WM_SHOW_EDITOR_EXTERNAL, 0, 0);
            }
            return None;
        }
        Some(h as isize)
    }
}

/// 对外部控制台窗口设置/取消反录屏（WDA_EXCLUDEFROMCAPTURE）
///
/// Windows 11 DWM 在窗口经过 `SW_HIDE -> SW_SHOW`（如隐藏到托盘后再重开）时，
/// 虽仍报告 `0x11`，但内部合成器会退化为纯黑矩形；先原子清零再立刻重设可彻底消除黑屏窗口。
pub fn set_window_capture_excluded(hwnd: isize, excluded: bool) -> bool {
    if hwnd == 0 {
        return false;
    }
    unsafe {
        let h = hwnd as HWND;
        if excluded {
            let _ = SetWindowDisplayAffinity(h, WDA_NONE);
            SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) != 0
        } else {
            SetWindowDisplayAffinity(h, WDA_NONE) != 0
        }
    }
}

/// 查询指定 Win32 窗口当前是否可见
pub fn is_window_visible(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    unsafe { IsWindowVisible(hwnd as HWND) != 0 }
}

/// 按浅色/深色主题动态同步 Windows 11 原生标题栏外观与底色，彻底消除割裂感
pub fn apply_window_titlebar_theme(hwnd: isize, dark: bool) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let h = hwnd as HWND;
        let dark_flag: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark_flag as *const _ as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        // COLORREF (0x00BBGGRR): 深色 #0F0F10，浅色 #F4F5F7
        let caption_color: u32 = if dark { 0x00100F0F } else { 0x00F7F5F4 };
        let _ = DwmSetWindowAttribute(
            h,
            35,
            &caption_color as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let text_color: u32 = if dark { 0x00C8C8D0 } else { 0x0037291F };
        let _ = DwmSetWindowAttribute(
            h,
            36,
            &text_color as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let border_color: u32 = if dark { 0x002B2626 } else { 0x00DCE0E8 };
        let _ = DwmSetWindowAttribute(
            h,
            34,
            &border_color as *const _ as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// 通过 PrintWindow(PW_RENDERFULLCONTENT) 抓拍指定窗口真实渲染画面（仅用于自测视觉验收）
pub fn capture_window_rgba(hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
    #[link(name = "user32")]
    extern "system" {
        fn PrintWindow(hwnd: HWND, hdc_blt: HDC, n_flags: u32) -> BOOL;
    }
    if hwnd == 0 {
        return None;
    }
    unsafe {
        let h = hwnd as HWND;
        let mut rc: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut rc) == 0 {
            return None;
        }
        let w = (rc.right - rc.left).max(1);
        let h_px = (rc.bottom - rc.top).max(1);
        let screen_dc = GetDC(null_mut());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h_px,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut c_void = null_mut();
        let hbmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if hbmp.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
            return None;
        }
        let old = SelectObject(mem_dc, hbmp);
        // PW_RENDERFULLCONTENT = 2 (捕获 DWM/OpenGL 硬件加速内容)
        PrintWindow(h, mem_dc, 2);
        let src = std::slice::from_raw_parts(bits as *const u8, (w * h_px * 4) as usize);
        let mut rgba = vec![255u8; (w * h_px * 4) as usize];
        for i in 0..(w * h_px) as usize {
            rgba[i * 4] = src[i * 4 + 2];
            rgba[i * 4 + 1] = src[i * 4 + 1];
            rgba[i * 4 + 2] = src[i * 4];
            rgba[i * 4 + 3] = 255;
        }
        SelectObject(mem_dc, old);
        DeleteObject(hbmp);
        DeleteDC(mem_dc);
        ReleaseDC(null_mut(), screen_dc);
        Some((w as u32, h_px as u32, rgba))
    }
}

/// 查找当前进程的 egui 控制台主窗口句柄（排除引擎自身的假桌面/镜像/托盘窗口）
pub fn find_editor_hwnd() -> Option<isize> {
    struct Search {
        pid: u32,
        found: HWND,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let s = &mut *(lparam as *mut Search);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != s.pid {
            return 1;
        }
        let cls = get_class_name(hwnd);
        if cls == TRAY_HOST_CLASS || cls == FAKE_WND_CLASS || cls == MIRROR_WND_CLASS {
            return 1;
        }
        if IsWindowVisible(hwnd) != 0 {
            let mut rc: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut rc) != 0 && (rc.right - rc.left) > 200 {
                s.found = hwnd;
                return 0;
            }
        }
        1
    }
    unsafe {
        let mut s = Search {
            pid: GetCurrentProcessId(),
            found: null_mut(),
        };
        EnumWindows(Some(cb), &mut s as *mut _ as LPARAM);
        if s.found.is_null() {
            None
        } else {
            Some(s.found as isize)
        }
    }
}

/// 将隐藏或最小化的编辑器窗口立即拉回前台，并重置反录屏状态防止 Win11 DWM 黑屏退化
pub fn wake_editor_window(hwnd: isize, exclude_from_capture: bool) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let h = hwnd as HWND;
        ShowWindow(h, SW_SHOW);
        ShowWindow(h, SW_RESTORE);
        if exclude_from_capture {
            let _ = SetWindowDisplayAffinity(h, WDA_NONE);
            let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
        }
        SetForegroundWindow(h);
    }
}

/// 枚举全部显示器物理参数（含负坐标副屏与工作区任务栏位置）
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = &mut *(lparam as *mut Vec<MonitorInfo>);
        let mut mi: MONITORINFOEXW = std::mem::zeroed();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut mi.monitorInfo) != 0 {
            let end = mi
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(mi.szDevice.len());
            let dev = String::from_utf16_lossy(&mi.szDevice[..end]);
            let r = mi.monitorInfo.rcMonitor;
            let w = mi.monitorInfo.rcWork;
            let primary = (mi.monitorInfo.dwFlags & 1) != 0;
            let idx = list.len() + 1;
            let display_label = if primary {
                format!("主显示器 {} ({}×{})", idx, r.right - r.left, r.bottom - r.top)
            } else {
                format!("副显示器 {} ({}×{})", idx, r.right - r.left, r.bottom - r.top)
            };
            list.push(MonitorInfo {
                device_name: dev,
                display_label,
                primary,
                left: r.left,
                top: r.top,
                width: (r.right - r.left).max(1),
                height: (r.bottom - r.top).max(1),
                work_left: w.left,
                work_top: w.top,
                work_width: (w.right - w.left).max(1),
                work_height: (w.bottom - w.top).max(1),
            });
        }
        1
    }

    // 主屏排第一
    let mut list: Vec<MonitorInfo> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(cb), &mut list as *mut _ as LPARAM);
    }
    list.sort_by_key(|m| (!m.primary, m.left, m.top));
    list
}

/// 模拟 OBS / 桌面采集软件抓取指定显示器的画面，返回缩略 RGBA 像素，供用户在软件内一键验真！
pub fn capture_monitor_as_recorder(mon: &MonitorInfo) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let screen_dc = GetDC(null_mut());
        if screen_dc.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: mon.width,
            biHeight: -mon.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut c_void = null_mut();
        let hbmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if hbmp.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
            return None;
        }
        let old = SelectObject(mem_dc, hbmp);
        BitBlt(
            mem_dc,
            0,
            0,
            mon.width,
            mon.height,
            screen_dc,
            mon.left,
            mon.top,
            SRCCOPY,
        );
        let src = std::slice::from_raw_parts(bits as *const u8, (mon.width * mon.height * 4) as usize);

        // 缩放到 800 宽左右便于 UI 流畅弹窗展示
        let target_w = (mon.width as u32).min(960);
        let target_h = ((mon.height as f32 / mon.width.max(1) as f32) * target_w as f32)
            .round()
            .max(60.0) as u32;

        let mut rgba = vec![255u8; (target_w * target_h * 4) as usize];
        let sx = mon.width as f32 / target_w as f32;
        let sy = mon.height as f32 / target_h as f32;
        for ty in 0..target_h {
            let py = ((ty as f32 * sy) as i32).clamp(0, mon.height - 1);
            for tx in 0..target_w {
                let px = ((tx as f32 * sx) as i32).clamp(0, mon.width - 1);
                let si = ((py * mon.width + px) * 4) as usize;
                let di = ((ty * target_w + tx) * 4) as usize;
                rgba[di] = src[si + 2];
                rgba[di + 1] = src[si + 1];
                rgba[di + 2] = src[si];
                rgba[di + 3] = 255;
            }
        }

        SelectObject(mem_dc, old);
        DeleteObject(hbmp);
        DeleteDC(mem_dc);
        ReleaseDC(null_mut(), screen_dc);
        Some((target_w, target_h, rgba))
    }
}

/// 面向 UI 线程的隐身桌面引擎句柄
pub struct OverlayEngineHandle {
    cmd_tx: mpsc::Sender<EngineCommand>,
    tray_rx: mpsc::Receiver<TrayEvent>,
    host_hwnd: Arc<AtomicIsize>,
    editor_hwnd: Arc<AtomicIsize>,
    force_quit: Arc<AtomicBool>,
    status: Arc<Mutex<EngineStatus>>,
    egui_ctx: Arc<Mutex<Option<egui::Context>>>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl OverlayEngineHandle {
    pub fn start(initial_config: AppConfig, shared_font: Option<Arc<Vec<u8>>>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>();
        let (tray_tx, tray_rx) = mpsc::channel::<TrayEvent>();
        let host_hwnd = Arc::new(AtomicIsize::new(0));
        let editor_hwnd = Arc::new(AtomicIsize::new(0));
        let force_quit = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(EngineStatus::default()));
        let egui_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));

        let host_clone = host_hwnd.clone();
        let editor_clone = editor_hwnd.clone();
        let fq_clone = force_quit.clone();
        let status_clone = status.clone();
        let ctx_clone = egui_ctx.clone();

        let join_handle = thread::spawn(move || {
            run_engine_thread(
                initial_config,
                shared_font,
                cmd_rx,
                tray_tx,
                host_clone,
                editor_clone,
                fq_clone,
                status_clone,
                ctx_clone,
            );
        });

        Self {
            cmd_tx,
            tray_rx,
            host_hwnd,
            editor_hwnd,
            force_quit,
            status,
            egui_ctx,
            join_handle: Some(join_handle),
        }
    }

    pub fn is_force_quit_requested(&self) -> bool {
        self.force_quit.load(Ordering::SeqCst)
    }

    pub fn bind_ui(&self, hwnd: isize, ctx: egui::Context) {
        self.editor_hwnd.store(hwnd, Ordering::SeqCst);
        if let Ok(mut guard) = self.egui_ctx.lock() {
            *guard = Some(ctx);
        }
    }

    pub fn apply_config(&self, cfg: AppConfig) {
        let _ = self.cmd_tx.send(EngineCommand::ApplyConfig(cfg));
        let h = self.host_hwnd.load(Ordering::SeqCst);
        if h != 0 {
            unsafe {
                PostMessageW(h as HWND, WM_ENGINE_CMD, 0, 0);
            }
        }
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
        let h = self.host_hwnd.load(Ordering::SeqCst);
        if h != 0 {
            unsafe {
                PostMessageW(h as HWND, WM_ENGINE_CMD, 0, 0);
            }
        }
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

// =========================================================================
// 后台引擎线程内部状态（纯单线程 Win32 STA，无跨线程 HWND 竞争）
// =========================================================================

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct DesktopHandles {
    /// 承载 SHELLDLL_DefView（真实桌面图标）的顶层窗口（WorkerW 或 Progman）
    defview_host: isize,
    /// 承载壁纸的独立 WorkerW（Win10/Win11 拆分层存在时非 0；未拆分时壁纸在 defview_host 内）
    workerw_bg: isize,
    /// 原生桌面图标网格像素间距 (cx, cy)
    icon_grid_px: (i32, i32),
    /// 桌面窗口整体虚拟屏幕坐标起点
    desktop_left: i32,
    desktop_top: i32,
}

struct FakeBuffer {
    hdc: HDC,
    hbmp: HBITMAP,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl FakeBuffer {
    unsafe fn new(width: i32, height: i32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let screen_dc = GetDC(null_mut());
        let hdc = CreateCompatibleDC(screen_dc);
        ReleaseDC(null_mut(), screen_dc);
        if hdc.is_null() {
            return None;
        }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut c_void = null_mut();
        let hbmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if hbmp.is_null() || bits.is_null() {
            DeleteDC(hdc);
            return None;
        }
        SelectObject(hdc, hbmp);
        Some(Self {
            hdc,
            hbmp,
            bits: bits as *mut u8,
            width: w,
            height: h,
        })
    }

    unsafe fn write_bgra(&mut self, src: &[u8]) {
        let len = (self.width * self.height * 4) as usize;
        let n = len.min(src.len());
        std::ptr::copy_nonoverlapping(src.as_ptr(), self.bits, n);
    }
}

impl Drop for FakeBuffer {
    fn drop(&mut self) {
        unsafe {
            if !self.hbmp.is_null() {
                DeleteObject(self.hbmp);
            }
            if !self.hdc.is_null() {
                DeleteDC(self.hdc);
            }
        }
    }
}

struct MonitorOverlay {
    mon: MonitorInfo,
    fake_hwnd: HWND,
    mirror_hwnd: HWND,
    fake_buf: Box<FakeBuffer>,
    thumb_bg: isize,
    thumb_icons: isize,
    mirror_mode_applied: Option<LocalViewMode>,
}

impl MonitorOverlay {
    unsafe fn clear_thumbnails(&mut self) {
        if self.thumb_icons != 0 {
            DwmUnregisterThumbnail(self.thumb_icons);
            self.thumb_icons = 0;
        }
        if self.thumb_bg != 0 {
            DwmUnregisterThumbnail(self.thumb_bg);
            self.thumb_bg = 0;
        }
    }

    unsafe fn destroy(mut self) {
        self.clear_thumbnails();
        if !self.mirror_hwnd.is_null() {
            DestroyWindow(self.mirror_hwnd);
        }
        if !self.fake_hwnd.is_null() {
            SetWindowLongPtrW(self.fake_hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.fake_hwnd);
        }
    }
}

struct EngineState {
    config: AppConfig,
    renderer: DesktopRenderer,
    host_hwnd: HWND,
    tray_icon_active: HICON,
    tray_icon_paused: HICON,
    tray_added: bool,
    desktop: DesktopHandles,
    monitors: Vec<MonitorInfo>,
    overlays: Vec<MonitorOverlay>,
    scratch_bgra: Vec<u8>,
    cmd_rx: mpsc::Receiver<EngineCommand>,
    tray_tx: mpsc::Sender<TrayEvent>,
    editor_hwnd: Arc<AtomicIsize>,
    force_quit: Arc<AtomicBool>,
    status: Arc<Mutex<EngineStatus>>,
    egui_ctx: Arc<Mutex<Option<egui::Context>>>,
    last_clock_sec: u32,
    last_clock_min: u32,
    last_rendered_scene: Option<ScenePreset>,
}

thread_local! {
    static ENGINE_PTR: RefCell<*mut EngineState> = const { RefCell::new(null_mut()) };
}

static ALLOW_Z_UPDATE: AtomicBool = AtomicBool::new(false);

fn with_z_update<F: FnOnce()>(f: F) {
    ALLOW_Z_UPDATE.store(true, Ordering::SeqCst);
    f();
    ALLOW_Z_UPDATE.store(false, Ordering::SeqCst);
}

#[allow(clippy::too_many_arguments)]
fn run_engine_thread(
    initial_config: AppConfig,
    shared_font: Option<Arc<Vec<u8>>>,
    cmd_rx: mpsc::Receiver<EngineCommand>,
    tray_tx: mpsc::Sender<TrayEvent>,
    host_hwnd_out: Arc<AtomicIsize>,
    editor_hwnd: Arc<AtomicIsize>,
    force_quit: Arc<AtomicBool>,
    status: Arc<Mutex<EngineStatus>>,
    egui_ctx: Arc<Mutex<Option<egui::Context>>>,
) {
    unsafe {
        let hinst = GetModuleHandleW(null());
        register_engine_classes(hinst);

        let host_cls = to_wide_null(TRAY_HOST_CLASS);
        let host_title = to_wide_null("DeskCloakHost");
        let host_hwnd = CreateWindowExW(
            0,
            host_cls.as_ptr(),
            host_title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        );
        if host_hwnd.is_null() {
            return;
        }
        host_hwnd_out.store(host_hwnd as isize, Ordering::SeqCst);

        let tray_icon_active = create_tray_hicon(true);
        let tray_icon_paused = create_tray_hicon(false);
        let monitors = enumerate_monitors();
        let desktop = find_desktop_handles();

        let mut state = Box::new(EngineState {
            config: initial_config,
            renderer: DesktopRenderer::new(shared_font),
            host_hwnd,
            tray_icon_active,
            tray_icon_paused,
            tray_added: false,
            desktop,
            monitors,
            overlays: Vec::new(),
            scratch_bgra: Vec::new(),
            cmd_rx,
            tray_tx,
            editor_hwnd,
            force_quit,
            status,
            egui_ctx,
            last_clock_sec: 99,
            last_clock_min: 99,
            last_rendered_scene: None,
        });

        let state_ptr: *mut EngineState = &mut *state;
        ENGINE_PTR.with(|p| *p.borrow_mut() = state_ptr);

        state.setup_tray();
        state.sync_overlays(true);

        // 监听前台窗口变化，第一时间拦截 Win+D 桌面浮起防穿帮
        let fg_hook: HWINEVENTHOOK = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        // 500ms 守护（防 Win+D、防 explorer 重启、显示器变动检测） + 1s 时钟检查
        SetTimer(host_hwnd, TIMER_GUARD_ID, 500, None);
        SetTimer(host_hwnd, TIMER_CLOCK_ID, 1000, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // 优雅清理所有资源，确保 100% 恢复原系统桌面状态
        KillTimer(host_hwnd, TIMER_GUARD_ID);
        KillTimer(host_hwnd, TIMER_CLOCK_ID);
        if !fg_hook.is_null() {
            UnhookWinEvent(fg_hook);
        }
        state.destroy_all_overlays();
        state.remove_tray();
        if !state.tray_icon_active.is_null() {
            DestroyIcon(state.tray_icon_active);
        }
        if !state.tray_icon_paused.is_null() {
            DestroyIcon(state.tray_icon_paused);
        }
        ENGINE_PTR.with(|p| *p.borrow_mut() = null_mut());
        DestroyWindow(host_hwnd);
        host_hwnd_out.store(0, Ordering::SeqCst);
    }
}

unsafe fn register_engine_classes(hinst: *mut c_void) {
    let host_cls = to_wide_null(TRAY_HOST_CLASS);
    let wc_host = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(host_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: host_cls.as_ptr(),
        hIconSm: null_mut(),
    };
    RegisterClassExW(&wc_host);

    let fake_cls = to_wide_null(FAKE_WND_CLASS);
    let wc_fake = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(fake_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: fake_cls.as_ptr(),
        hIconSm: null_mut(),
    };
    RegisterClassExW(&wc_fake);

    let mirror_cls = to_wide_null(MIRROR_WND_CLASS);
    let wc_mirror = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(mirror_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: mirror_cls.as_ptr(),
        hIconSm: null_mut(),
    };
    RegisterClassExW(&wc_mirror);
}

impl EngineState {
    unsafe fn setup_tray(&mut self) {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.host_hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = if self.config.enabled {
            self.tray_icon_active
        } else {
            self.tray_icon_paused
        };
        let tip = if self.config.enabled {
            "DeskCloak · 录屏隐身假桌面生效中"
        } else {
            "DeskCloak · 已暂停"
        };
        write_wide_buf(&mut nid.szTip, tip);
        let cmd = if self.tray_added { NIM_MODIFY } else { NIM_ADD };
        if Shell_NotifyIconW(cmd, &nid) != 0 {
            self.tray_added = true;
        }
    }

    unsafe fn remove_tray(&mut self) {
        if !self.tray_added {
            return;
        }
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.host_hwnd;
        nid.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &nid);
        self.tray_added = false;
    }

    unsafe fn destroy_all_overlays(&mut self) {
        for ov in self.overlays.drain(..) {
            ov.destroy();
        }
        self.last_rendered_scene = None;
    }

    unsafe fn sync_overlays(&mut self, force_redraw: bool) {
        self.setup_tray();
        self.monitors = enumerate_monitors();
        let new_desktop = find_desktop_handles();
        let desktop_changed = new_desktop != self.desktop;
        self.desktop = new_desktop;

        if !self.config.enabled || self.desktop.defview_host == 0 {
            self.destroy_all_overlays();
            self.publish_status();
            return;
        }

        // 筛选需要启用的显示器列表（黑名单机制：全部关掉时返回空，绝不反向全开）
        let active_monitors: Vec<MonitorInfo> = self
            .monitors
            .iter()
            .filter(|m| self.config.is_monitor_enabled(&m.device_name))
            .cloned()
            .collect();

        // 如果显示器拓扑变化（热插拔/分辨率变/开关某屏），重建叠加层
        let topo_mismatch = self.overlays.len() != active_monitors.len()
            || self.overlays.iter().zip(active_monitors.iter()).any(|(ov, m)| {
                ov.mon.device_name != m.device_name
                    || ov.mon.left != m.left
                    || ov.mon.top != m.top
                    || ov.mon.width != m.width
                    || ov.mon.height != m.height
            });

        if topo_mismatch {
            self.destroy_all_overlays();
            let hinst = GetModuleHandleW(null());
            for m in active_monitors {
                if let Some(ov) = create_monitor_overlay(hinst, m) {
                    self.overlays.push(ov);
                }
            }
        }

        // 绑定或更新真桌面镜像 DWM Thumbnail 与本机视觉模式
        let desired_view = self.config.local_view_mode;
        for ov in &mut self.overlays {
            if topo_mismatch || desktop_changed || ov.mirror_mode_applied != Some(desired_view) {
                rebind_mirror_thumbnails(ov, &self.desktop, desired_view);
            }
        }

        // 按需重绘假桌面画面
        let active_scene = self.config.active_scene().clone();
        let scene_changed = self
            .last_rendered_scene
            .as_ref()
            .map(|s| s != &active_scene)
            .unwrap_or(true);

        if force_redraw || topo_mismatch || scene_changed {
            self.redraw_all_fake_desktops(&active_scene);
            self.last_rendered_scene = Some(active_scene);
        }

        self.enforce_z_order();
        self.publish_status();
    }

    unsafe fn redraw_all_fake_desktops(&mut self, scene: &ScenePreset) {
        for ov in &mut self.overlays {
            let pm = self
                .renderer
                .render_scene(scene, ov.mon.width as u32, ov.mon.height as u32);
            DesktopRenderer::pixmap_to_bgra(&pm, &mut self.scratch_bgra);
            ov.fake_buf.write_bgra(&self.scratch_bgra);
            InvalidateRect(ov.fake_hwnd, null(), 0);
            UpdateWindow(ov.fake_hwnd);
        }
    }

    /// 核心 Z-Order 守卫：确保 [所有普通应用] > mirror(WDA_EXCLUDEFROMCAPTURE) > fake(假桌面) > [真实桌面 WorkerW]
    /// 同时完整兼容 Win+D（显示桌面时真实桌面被提升，自动把 mirror 和 fake 紧贴在真实桌面正上方不穿帮！）
    unsafe fn enforce_z_order(&self) {
        if self.overlays.is_empty() || self.desktop.defview_host == 0 {
            return;
        }
        let desk = self.desktop.defview_host as HWND;
        if IsWindow(desk) == 0 {
            return;
        }

        with_z_update(|| {
            // 检测 desk 是否处于任意假桌面窗口上方（例如刚按了 Win+D）
            let mut desk_is_above_fake = false;
            if let Some(first) = self.overlays.first() {
                let mut cur = GetWindow(first.fake_hwnd, GW_HWNDPREV);
                while !cur.is_null() {
                    if cur == desk {
                        desk_is_above_fake = true;
                        break;
                    }
                    cur = GetWindow(cur, GW_HWNDPREV);
                }
            }

            if desk_is_above_fake {
                // Win+D 状态：把所有 mirror/fake 精准插到 desk 正上方（若 desk 已在最顶则用 HWND_TOP = null）
                let insert_after = GetWindow(desk, GW_HWNDPREV);
                let mut anchor = insert_after;
                for ov in &self.overlays {
                    SetWindowPos(
                        ov.mirror_hwnd,
                        anchor,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    SetWindowPos(
                        ov.fake_hwnd,
                        ov.mirror_hwnd,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    anchor = ov.fake_hwnd;
                }
            } else {
                // 正常状态：确认每对 (mirror, fake) 都老老实实沉在所有普通应用窗口最下方、desk 正上方
                let mut need_fix = false;
                for ov in &self.overlays {
                    // 检查 mirror 下方是否紧跟 fake（跳过不可见窗口）
                    let mut cur = GetWindow(ov.mirror_hwnd, GW_HWNDNEXT);
                    let mut saw_fake = false;
                    while !cur.is_null() {
                        if cur == ov.fake_hwnd {
                            saw_fake = true;
                            break;
                        }
                        if IsWindowVisible(cur) != 0 && !self.is_own_overlay(cur) {
                            // 有其他可见普通窗口跑到了 mirror 和 fake 之间！
                            need_fix = true;
                            break;
                        }
                        cur = GetWindow(cur, GW_HWNDNEXT);
                    }
                    if !saw_fake {
                        need_fix = true;
                    }
                    // 检查 fake 下方是否还有普通应用窗口（应当只有同组假桌面、WorkerW/Progman）
                    let mut cur2 = GetWindow(ov.fake_hwnd, GW_HWNDNEXT);
                    while !cur2.is_null() {
                        if cur2 == desk {
                            break;
                        }
                        if IsWindowVisible(cur2) != 0 && !self.is_own_overlay(cur2) {
                            let c = get_class_name(cur2);
                            if c != "WorkerW" && c != "Progman" && c != "EdgeUiInputTopWndClass" {
                                need_fix = true;
                                break;
                            }
                        }
                        cur2 = GetWindow(cur2, GW_HWNDNEXT);
                    }
                    if need_fix {
                        break;
                    }
                }

                if need_fix {
                    // 先把所有 mirror 放 HWND_BOTTOM，再把所有 fake 放 HWND_BOTTOM -> 普通窗口 > mirrors > fakes > WorkerW
                    for ov in &self.overlays {
                        SetWindowPos(
                            ov.mirror_hwnd,
                            HWND_BOTTOM,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                    for ov in &self.overlays {
                        SetWindowPos(
                            ov.fake_hwnd,
                            HWND_BOTTOM,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
            }
        });
    }

    fn is_own_overlay(&self, hwnd: HWND) -> bool {
        self.overlays
            .iter()
            .any(|ov| ov.fake_hwnd == hwnd || ov.mirror_hwnd == hwnd)
    }

    unsafe fn tick_guard(&mut self) {
        if !self.config.enabled {
            return;
        }
        // 检测 explorer.exe 重启、换壁纸导致 WorkerW 变化，或显示器热插拔
        let cur_desk = find_desktop_handles();
        let cur_mons = enumerate_monitors();
        let mon_changed = cur_mons.len() != self.monitors.len()
            || cur_mons
                .iter()
                .zip(self.monitors.iter())
                .any(|(a, b)| a.width != b.width || a.height != b.height || a.left != b.left || a.top != b.top);
        if cur_desk != self.desktop || mon_changed {
            self.sync_overlays(mon_changed);
        } else {
            self.enforce_z_order();
        }
    }

    unsafe fn tick_clock(&mut self) {
        if !self.config.enabled || self.overlays.is_empty() {
            return;
        }
        let scene = self.config.active_scene().clone();
        let mut has_clock = false;
        let mut has_seconds = false;
        for it in &scene.items {
            if !it.visible {
                continue;
            }
            if let ItemKind::ClockWidget { show_seconds, .. } = it.kind {
                has_clock = true;
                if show_seconds {
                    has_seconds = true;
                }
            }
        }
        if !has_clock {
            return;
        }
        let now = Local::now();
        let sec = now.second();
        let min = now.minute();
        let should_redraw = if has_seconds {
            sec != self.last_clock_sec
        } else {
            min != self.last_clock_min
        };
        if should_redraw {
            self.last_clock_sec = sec;
            self.last_clock_min = min;
            self.redraw_all_fake_desktops(&scene);
        }
    }

    unsafe fn drain_commands(&mut self) {
        let mut latest_cfg: Option<AppConfig> = None;
        let mut should_quit = false;
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                EngineCommand::ApplyConfig(c) => latest_cfg = Some(c),
                EngineCommand::Shutdown => should_quit = true,
            }
        }
        if should_quit {
            PostQuitMessage(0);
            return;
        }
        if let Some(cfg) = latest_cfg {
            self.config = cfg;
            self.sync_overlays(false);
        }
    }

    unsafe fn show_tray_menu(&mut self) {
        let hmenu = CreatePopupMenu();
        if hmenu.is_null() {
            return;
        }
        let add_item = |menu: *mut c_void, flags: u32, id: usize, text: &str| {
            let w = to_wide_null(text);
            AppendMenuW(menu, flags, id, w.as_ptr());
        };

        add_item(hmenu, MF_STRING, CMD_OPEN_UI as usize, "打开假桌面控制台 / 编辑器");
        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

        let en_flag = if self.config.enabled {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        add_item(hmenu, en_flag, CMD_TOGGLE_ENABLED as usize, "启用录屏隐身假桌面");

        let full_flag = if self.config.local_view_mode == LocalViewMode::FullRealDesktop {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let over_flag = if self.config.local_view_mode == LocalViewMode::RealIconsOverFake {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        add_item(
            hmenu,
            full_flag,
            CMD_VIEW_FULL_REAL as usize,
            "本机视觉：完整真实桌面（推荐）",
        );
        add_item(
            hmenu,
            over_flag,
            CMD_VIEW_ICONS_OVER_FAKE as usize,
            "本机视觉：假桌面 + 透视真图标",
        );

        // 场景切换子菜单
        let sub = CreatePopupMenu();
        if !sub.is_null() {
            for (idx, sc) in self.config.scenes.iter().enumerate() {
                let fl = if sc.id == self.config.active_scene_id {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING | MF_UNCHECKED
                };
                add_item(sub, fl, (CMD_PRESET_BASE as usize) + idx, &sc.name);
            }
            let sub_title = to_wide_null("切换假桌面方案");
            AppendMenuW(hmenu, MF_POPUP, sub as usize, sub_title.as_ptr());
        }

        AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
        add_item(hmenu, MF_STRING, CMD_QUIT as usize, "彻底退出 DeskCloak");

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(self.host_hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            self.host_hwnd,
            null(),
        ) as u32;
        DestroyMenu(hmenu);

        match cmd {
            CMD_OPEN_UI => self.notify_show_editor(),
            CMD_TOGGLE_ENABLED => {
                self.config.enabled = !self.config.enabled;
                let _ = self.config.save();
                self.sync_overlays(false);
                self.send_tray_event(TrayEvent::SetEnabled(self.config.enabled));
            }
            CMD_VIEW_FULL_REAL => {
                self.config.local_view_mode = LocalViewMode::FullRealDesktop;
                let _ = self.config.save();
                self.sync_overlays(false);
                self.send_tray_event(TrayEvent::SetLocalViewMode(LocalViewMode::FullRealDesktop));
            }
            CMD_VIEW_ICONS_OVER_FAKE => {
                self.config.local_view_mode = LocalViewMode::RealIconsOverFake;
                let _ = self.config.save();
                self.sync_overlays(false);
                self.send_tray_event(TrayEvent::SetLocalViewMode(LocalViewMode::RealIconsOverFake));
            }
            CMD_QUIT => {
                let _ = self.config.save();
                self.force_quit.store(true, Ordering::SeqCst);
                self.send_tray_event(TrayEvent::QuitApp);
                // 即使主窗隐藏在托盘不触发 egui update，发 WM_CLOSE 也能立即唤醒并干净退出
                let hwnd = self.editor_hwnd.load(Ordering::SeqCst);
                if hwnd != 0 {
                    ShowWindow(hwnd as HWND, SW_SHOW);
                    if self.config.exclude_editor_from_capture {
                        let _ = SetWindowDisplayAffinity(hwnd as HWND, WDA_NONE);
                        let _ = SetWindowDisplayAffinity(hwnd as HWND, WDA_EXCLUDEFROMCAPTURE);
                    }
                    PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
                } else {
                    PostQuitMessage(0);
                }
            }
            c if c >= CMD_PRESET_BASE => {
                let idx = (c - CMD_PRESET_BASE) as usize;
                if let Some(sc) = self.config.scenes.get(idx) {
                    let id = sc.id.clone();
                    self.config.active_scene_id = id.clone();
                    let _ = self.config.save();
                    self.sync_overlays(true);
                    self.send_tray_event(TrayEvent::SwitchScene(id));
                }
            }
            _ => {}
        }
    }

    fn notify_show_editor(&self) {
        let hwnd = self.editor_hwnd.load(Ordering::SeqCst);
        wake_editor_window(hwnd, self.config.exclude_editor_from_capture);
        self.send_tray_event(TrayEvent::ShowEditor);
    }

    fn send_tray_event(&self, ev: TrayEvent) {
        let _ = self.tray_tx.send(ev);
        if let Ok(guard) = self.egui_ctx.lock() {
            if let Some(ctx) = guard.as_ref() {
                ctx.request_repaint();
            }
        }
    }

    fn publish_status(&self) {
        if let Ok(mut st) = self.status.lock() {
            st.monitors = self.monitors.clone();
            st.active_overlay_count = self.overlays.len();
            st.desktop_detected = self.desktop.defview_host != 0;
            st.desktop_icon_grid_px = self.desktop.icon_grid_px;
            st.desktop_desc = if self.desktop.defview_host == 0 {
                "未检测到 Windows 桌面图标宿主窗口".into()
            } else if self.desktop.workerw_bg != 0 {
                format!(
                    "已锁定双层桌面（壁纸 0x{:X} + 图标 0x{:X}）",
                    self.desktop.workerw_bg as usize, self.desktop.defview_host as usize
                )
            } else {
                format!("已锁定单层融合桌面（0x{:X}）", self.desktop.defview_host as usize)
            };
        }
    }
}

unsafe fn create_monitor_overlay(hinst: *mut c_void, mon: MonitorInfo) -> Option<MonitorOverlay> {
    let fake_buf = Box::new(FakeBuffer::new(mon.width, mon.height)?);
    let fake_cls = to_wide_null(FAKE_WND_CLASS);
    let mirror_cls = to_wide_null(MIRROR_WND_CLASS);
    let title_fake = to_wide_null(&format!("DeskCloak_Fake_{}", mon.device_name));
    let title_mirror = to_wide_null(&format!("DeskCloak_Mirror_{}", mon.device_name));

    let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;

    let fake_hwnd = CreateWindowExW(
        ex,
        fake_cls.as_ptr(),
        title_fake.as_ptr(),
        WS_POPUP,
        mon.left,
        mon.top,
        mon.width,
        mon.height,
        null_mut(),
        null_mut(),
        hinst,
        null_mut(),
    );
    if fake_hwnd.is_null() {
        return None;
    }
    SetWindowLongPtrW(
        fake_hwnd,
        GWLP_USERDATA,
        (&*fake_buf as *const FakeBuffer) as isize,
    );
    SetLayeredWindowAttributes(fake_hwnd, 0, 255, LWA_ALPHA);

    let mirror_hwnd = CreateWindowExW(
        ex,
        mirror_cls.as_ptr(),
        title_mirror.as_ptr(),
        WS_POPUP,
        mon.left,
        mon.top,
        mon.width,
        mon.height,
        null_mut(),
        null_mut(),
        hinst,
        null_mut(),
    );
    if mirror_hwnd.is_null() {
        SetWindowLongPtrW(fake_hwnd, GWLP_USERDATA, 0);
        DestroyWindow(fake_hwnd);
        return None;
    }

    // 先初始化 Layered 不透明度再显示，避免首帧未初始化闪动
    SetLayeredWindowAttributes(mirror_hwnd, 0, 255, LWA_ALPHA);
    // 核心：仅对本机肉眼可见，OBS/腾讯会议/微信/Win+G 等录屏软件完全隐身！
    SetWindowDisplayAffinity(mirror_hwnd, WDA_EXCLUDEFROMCAPTURE);

    with_z_update(|| {
        ShowWindow(mirror_hwnd, SW_SHOWNOACTIVATE);
        ShowWindow(fake_hwnd, SW_SHOWNOACTIVATE);
        SetWindowPos(
            mirror_hwnd,
            HWND_BOTTOM,
            mon.left,
            mon.top,
            mon.width,
            mon.height,
            SWP_NOACTIVATE,
        );
        SetWindowPos(
            fake_hwnd,
            HWND_BOTTOM,
            mon.left,
            mon.top,
            mon.width,
            mon.height,
            SWP_NOACTIVATE,
        );
    });

    Some(MonitorOverlay {
        mon,
        fake_hwnd,
        mirror_hwnd,
        fake_buf,
        thumb_bg: 0,
        thumb_icons: 0,
        mirror_mode_applied: None,
    })
}

unsafe fn rebind_mirror_thumbnails(
    ov: &mut MonitorOverlay,
    desk: &DesktopHandles,
    mode: LocalViewMode,
) {
    ov.clear_thumbnails();
    if desk.defview_host == 0 {
        return;
    }

    let src_left = ov.mon.left - desk.desktop_left;
    let src_top = ov.mon.top - desk.desktop_top;
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_RECTSOURCE
            | DWM_TNP_OPACITY
            | DWM_TNP_VISIBLE
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: RECT {
            left: 0,
            top: 0,
            right: ov.mon.width,
            bottom: ov.mon.height,
        },
        rcSource: RECT {
            left: src_left,
            top: src_top,
            right: src_left + ov.mon.width,
            bottom: src_top + ov.mon.height,
        },
        opacity: 255,
        fVisible: 1,
        fSourceClientAreaOnly: 0,
    };

    match mode {
        LocalViewMode::FullRealDesktop => {
            SetWindowLongPtrW(ov.mirror_hwnd, GWLP_USERDATA, 0);
            SetLayeredWindowAttributes(ov.mirror_hwnd, 0, 255, LWA_ALPHA);
            if desk.workerw_bg != 0 {
                let mut t_bg = 0isize;
                if DwmRegisterThumbnail(ov.mirror_hwnd, desk.workerw_bg as HWND, &mut t_bg) == 0 {
                    DwmUpdateThumbnailProperties(t_bg, &props);
                    ov.thumb_bg = t_bg;
                }
            }
            let mut t_ic = 0isize;
            if DwmRegisterThumbnail(ov.mirror_hwnd, desk.defview_host as HWND, &mut t_ic) == 0 {
                DwmUpdateThumbnailProperties(t_ic, &props);
                ov.thumb_icons = t_ic;
            }
        }
        LocalViewMode::RealIconsOverFake => {
            // 窗口底色刷成罕见洋红并 ColorKey 抠透，仅渲染 defview_host（带透明底的真实图标层）
            SetWindowLongPtrW(ov.mirror_hwnd, GWLP_USERDATA, 1);
            SetLayeredWindowAttributes(ov.mirror_hwnd, MIRROR_COLORKEY, 255, LWA_COLORKEY);
            let mut t_ic = 0isize;
            if DwmRegisterThumbnail(ov.mirror_hwnd, desk.defview_host as HWND, &mut t_ic) == 0 {
                DwmUpdateThumbnailProperties(t_ic, &props);
                ov.thumb_icons = t_ic;
            }
        }
    }

    InvalidateRect(ov.mirror_hwnd, null(), 1);
    UpdateWindow(ov.mirror_hwnd);
    ov.mirror_mode_applied = Some(mode);
}

unsafe fn find_desktop_handles() -> DesktopHandles {
    struct Search {
        defview_host: HWND,
        workerw_bg: HWND,
    }
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let s = &mut *(lparam as *mut Search);
        let cls = get_class_name(hwnd);
        if cls == "WorkerW" || cls == "Progman" {
            let def = FindWindowExW(hwnd, null_mut(), to_wide_null("SHELLDLL_DefView").as_ptr(), null());
            if !def.is_null() {
                s.defview_host = hwnd;
                // 若是拆分后的 WorkerW，紧跟其后往往还有一个负责画真实壁纸的可见全屏 WorkerW
                if cls == "WorkerW" {
                    let next_w =
                        FindWindowExW(null_mut(), hwnd, to_wide_null("WorkerW").as_ptr(), null());
                    if !next_w.is_null() && IsWindowVisible(next_w) != 0 {
                        let mut r1: RECT = std::mem::zeroed();
                        let mut r2: RECT = std::mem::zeroed();
                        GetWindowRect(hwnd, &mut r1);
                        GetWindowRect(next_w, &mut r2);
                        if (r2.right - r2.left) >= (r1.right - r1.left) / 2 {
                            s.workerw_bg = next_w;
                        }
                    }
                }
                return 0;
            }
        }
        1
    }

    let mut s = Search {
        defview_host: null_mut(),
        workerw_bg: null_mut(),
    };
    EnumWindows(Some(enum_cb), &mut s as *mut _ as LPARAM);

    if s.defview_host.is_null() {
        let progman = FindWindowW(to_wide_null("Progman").as_ptr(), null());
        s.defview_host = progman;
    }

    let mut rc: RECT = std::mem::zeroed();
    let mut icon_grid_px = (76, 100);
    if !s.defview_host.is_null() {
        GetWindowRect(s.defview_host, &mut rc);
        let def = FindWindowExW(
            s.defview_host,
            null_mut(),
            to_wide_null("SHELLDLL_DefView").as_ptr(),
            null(),
        );
        if !def.is_null() {
            let lv = FindWindowExW(
                def,
                null_mut(),
                to_wide_null("SysListView32").as_ptr(),
                null(),
            );
            if !lv.is_null() {
                let packed = SendMessageW(lv, 0x1033, 0, 0) as usize;
                let cx = (packed & 0xFFFF) as i32;
                let cy = ((packed >> 16) & 0xFFFF) as i32;
                if (48..=220).contains(&cx) && (60..=240).contains(&cy) {
                    icon_grid_px = (cx, cy);
                }
            }
        }
    }

    DesktopHandles {
        defview_host: s.defview_host as isize,
        workerw_bg: s.workerw_bg as isize,
        icon_grid_px,
        desktop_left: rc.left,
        desktop_top: rc.top,
    }
}

unsafe fn get_class_name(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 128];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize])
    } else {
        String::new()
    }
}

fn write_wide_buf(dst: &mut [u16], text: &str) {
    dst.fill(0);
    for (i, ch) in text.encode_utf16().take(dst.len().saturating_sub(1)).enumerate() {
        dst[i] = ch;
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    ENGINE_PTR.with(|p| {
        let ptr = *p.borrow();
        if !ptr.is_null() {
            (*ptr).enforce_z_order();
        }
    });
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = ENGINE_PTR.with(|p| {
        let ptr = *p.borrow();
        if ptr.is_null() {
            return false;
        }
        let state = &mut *ptr;
        match msg {
            WM_ENGINE_CMD => {
                state.drain_commands();
                true
            }
            WM_SHOW_EDITOR_EXTERNAL => {
                state.notify_show_editor();
                true
            }
            WM_TIMER => {
                if wparam == TIMER_GUARD_ID {
                    state.tick_guard();
                } else if wparam == TIMER_CLOCK_ID {
                    state.tick_clock();
                }
                true
            }
            WM_TRAY_ICON => {
                let mouse_msg = (lparam as u32) & 0xFFFF;
                if mouse_msg == WM_LBUTTONUP || mouse_msg == WM_LBUTTONDBLCLK {
                    state.notify_show_editor();
                } else if mouse_msg == WM_RBUTTONUP {
                    state.show_tray_menu();
                }
                true
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                true
            }
            _ => false,
        }
    });
    if handled {
        0
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn fake_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => 1,
        WM_WINDOWPOSCHANGING => {
            if !ALLOW_Z_UPDATE.load(Ordering::SeqCst) {
                let wp = lparam as *mut windows_sys::Win32::UI::WindowsAndMessaging::WINDOWPOS;
                if !wp.is_null() {
                    (*wp).flags |= SWP_NOZORDER | SWP_NOACTIVATE;
                }
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let buf_ptr =
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
                    as *const FakeBuffer;
            if !buf_ptr.is_null() {
                let fb = &*buf_ptr;
                BitBlt(hdc, 0, 0, fb.width, fb.height, fb.hdc, 0, 0, SRCCOPY);
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn mirror_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_WINDOWPOSCHANGING => {
            if !ALLOW_Z_UPDATE.load(Ordering::SeqCst) {
                let wp = lparam as *mut windows_sys::Win32::UI::WindowsAndMessaging::WINDOWPOS;
                if !wp.is_null() {
                    (*wp).flags |= SWP_NOZORDER | SWP_NOACTIVATE;
                }
            }
            0
        }
        WM_ERASEBKGND => {
            let mode_tag =
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            let color = if mode_tag == 1 {
                MIRROR_COLORKEY
            } else {
                0x00101218
            };
            let mut rc: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut rc);
            let local = RECT {
                left: 0,
                top: 0,
                right: rc.right - rc.left,
                bottom: rc.bottom - rc.top,
            };
            let br: HBRUSH = CreateSolidBrush(color);
            FillRect(wparam as HDC, &local, br);
            DeleteObject(br);
            1
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
