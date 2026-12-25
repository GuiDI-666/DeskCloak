use super::{
    capabilities_for_env, classify_windows_version, EngineCommand, EngineStatus, MonitorInfo,
    OsEnvironment, PlatformCapabilities, PlatformKind, TrayEvent,
};
use crate::icons::{create_tray_hicon, to_wide_null};
use crate::model::{AppConfig, ItemKind, LocalViewMode, ScenePreset};
use crate::renderer::DesktopRenderer;
use chrono::{Local, Timelike};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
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
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, EndMenu, EnumWindows, FindWindowExW, FindWindowW,
    GetClassNameW, GetCursorPos, GetMessageW, GetWindow, GetWindowRect, GetWindowThreadProcessId,
    IsWindow, IsWindowVisible, KillTimer, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SendMessageTimeoutW, SetForegroundWindow, SetLayeredWindowAttributes,
    SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    ShowWindowAsync, TrackPopupMenu, TranslateMessage, EVENT_SYSTEM_FOREGROUND, GWLP_USERDATA,
    GW_HWNDNEXT, GW_HWNDPREV, HICON, HWND_BOTTOM, LWA_ALPHA, LWA_COLORKEY, MA_NOACTIVATE,
    MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SMTO_ABORTIFHUNG,
    SMTO_NORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, SW_SHOW,
    SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CANCELMODE,
    WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_HOTKEY, WM_LBUTTONDBLCLK,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_NULL, WM_PAINT, WM_POWERBROADCAST, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_TIMER, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

const TRAY_HOST_CLASS: &str = "DeskCloak_TrayHostWnd_v1";
const FAKE_WND_CLASS: &str = "DeskCloak_FakeDesktopWnd_v1";
const MIRROR_WND_CLASS: &str = "DeskCloak_MirrorDesktopWnd_v1";

const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_ENGINE_CMD: u32 = WM_APP + 2;
const WM_SHOW_EDITOR_EXTERNAL: u32 = WM_APP + 3;

const TIMER_GUARD_ID: usize = 101;
const TIMER_CLOCK_ID: usize = 102;

const HOTKEY_TOGGLE_ENABLED: i32 = 1;
const HOTKEY_NEXT_SCENE: i32 = 2;
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;

static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

const CMD_OPEN_UI: u32 = 1001;
const CMD_TOGGLE_ENABLED: u32 = 1002;
const CMD_VIEW_FULL_REAL: u32 = 1003;
const CMD_VIEW_ICONS_OVER_FAKE: u32 = 1004;
const CMD_QUIT: u32 = 1005;
const CMD_PRESET_BASE: u32 = 2000;

/// 用于透明透视真图标模式的罕见色键（BGR = 0x00FE00FE 洋红，绝不与普通窗口冲突）
const MIRROR_COLORKEY: u32 = 0x00FE00FE;

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

/// 三级动态加载 DPI 感知，彻底兼容 Windows 7 / 8.1 / 10 (1507–22H2) / Windows 11：
/// 1. user32!SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2) (Win10 1703+)
/// 2. shcore!SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE) (Win8.1 / Win10 1507–1607)
/// 3. user32!SetProcessDPIAware() (Win7 / Vista 兜底)
pub fn init_process_dpi_awareness() {
    unsafe {
        let user32_name = to_wide_null("user32.dll");
        let user32 = GetModuleHandleW(user32_name.as_ptr());
        if !user32.is_null() {
            if let Some(p) = GetProcAddress(user32, c"SetProcessDpiAwarenessContext".as_ptr().cast())
            {
                let func: unsafe extern "system" fn(isize) -> BOOL = std::mem::transmute(p);
                // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                if func(-4) != 0 {
                    return;
                }
            }
        }
        let shcore_name = to_wide_null("shcore.dll");
        let shcore = LoadLibraryW(shcore_name.as_ptr());
        if !shcore.is_null() {
            if let Some(p) = GetProcAddress(shcore, c"SetProcessDpiAwareness".as_ptr().cast()) {
                let func: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(p);
                // PROCESS_PER_MONITOR_DPI_AWARE = 2
                if func(2) == 0 {
                    return;
                }
            }
        }
        if !user32.is_null() {
            if let Some(p) = GetProcAddress(user32, c"SetProcessDPIAware".as_ptr().cast()) {
                let func: unsafe extern "system" fn() -> BOOL = std::mem::transmute(p);
                let _ = func();
            }
        }
    }
}

#[repr(C)]
struct RtlOsVersionInfoW {
    dw_os_version_info_size: u32,
    dw_major_version: u32,
    dw_minor_version: u32,
    dw_build_number: u32,
    dw_platform_id: u32,
    sz_csd_version: [u16; 128],
}

fn query_real_windows_version() -> (u32, u32, u32) {
    unsafe {
        let ntdll_name = to_wide_null("ntdll.dll");
        let ntdll = GetModuleHandleW(ntdll_name.as_ptr());
        if !ntdll.is_null() {
            if let Some(p) = GetProcAddress(ntdll, c"RtlGetVersion".as_ptr().cast()) {
                let func: unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32 =
                    std::mem::transmute(p);
                let mut info: RtlOsVersionInfoW = std::mem::zeroed();
                info.dw_os_version_info_size = std::mem::size_of::<RtlOsVersionInfoW>() as u32;
                if func(&mut info) == 0 && info.dw_build_number > 0 {
                    return (
                        info.dw_major_version,
                        info.dw_minor_version,
                        info.dw_build_number,
                    );
                }
            }
        }
    }
    (10, 0, 19041)
}

pub fn detect_os_environment() -> OsEnvironment {
    static CACHED: OnceLock<OsEnvironment> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let (major, minor, build) = query_real_windows_version();
            let (os_name, os_version) = classify_windows_version(major, minor, build);
            let desktop_env = if build >= 26100 {
                "Windows 11 24H2+ Raised Shell (DWM)"
            } else if build >= 22000 {
                "Windows 11 Shell (DWM)"
            } else {
                "Windows 10 Shell (DWM)"
            };
            OsEnvironment {
                platform: PlatformKind::Windows,
                os_name,
                os_version,
                windows_build: Some(build),
                linux_session: None,
                desktop_env: desktop_env.into(),
            }
        })
        .clone()
}

/// 单实例检测：如果已有 DeskCloak 实例运行，自动唤起它的编辑器窗口并返回 None
pub fn acquire_single_instance_or_activate() -> Option<SingleInstanceGuard> {
    unsafe {
        let name = to_wide_null("Local\\DeskCloak_SingleInstance_Mutex_v1");
        let h = CreateMutexW(null(), 1, name.as_ptr());
        if h.is_null() {
            return None;
        }
        // ERROR_ALREADY_EXISTS = 183
        if GetLastError() == 183 {
            CloseHandle(h);
            let cls = to_wide_null(TRAY_HOST_CLASS);
            let existing = FindWindowW(cls.as_ptr(), null());
            if !existing.is_null() {
                PostMessageW(existing, WM_SHOW_EDITOR_EXTERNAL, 0, 0);
            }
            return None;
        }
        Some(SingleInstanceGuard { handle: h })
    }
}

/// 对外部控制台窗口设置/取消反录屏（WDA_EXCLUDEFROMCAPTURE）
///
/// - 低于 Windows 10 Build 19041（2004）不支持无黑框排除，直接返回 false 避免退化成黑框；
/// - Windows 11 DWM 在窗口经过 `SW_HIDE -> SW_SHOW` 后会退化为黑屏矩形，
///   开启时先原子清零 `WDA_NONE` 再立刻重设 `WDA_EXCLUDEFROMCAPTURE` 可彻底消除。
pub fn set_window_capture_excluded(hwnd: isize, excluded: bool) -> bool {
    if hwnd == 0 {
        return false;
    }
    let build = detect_os_environment().windows_build.unwrap_or(19041);
    if excluded && build < 19041 {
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

/// 按 Windows 系统版本分级同步原生标题栏深浅色与边框：
/// - Win10 1903/1909 (Build 18362–18363): DWM 属性 19
/// - Win10 2004+ (Build 19041–21999): DWM 属性 20
/// - Win11 (Build 22000+): DWM 属性 20 + 边框(34) / 标题底色(35) / 标题文字色(36)
pub fn apply_window_titlebar_theme(hwnd: isize, dark: bool) {
    if hwnd == 0 {
        return;
    }
    let build = detect_os_environment().windows_build.unwrap_or(22000);
    if build < 18362 {
        return;
    }
    unsafe {
        let h = hwnd as HWND;
        let dark_flag: i32 = if dark { 1 } else { 0 };
        let dark_attr: u32 = if build >= 19041 {
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32
        } else {
            19
        };
        let _ = DwmSetWindowAttribute(
            h,
            dark_attr,
            &dark_flag as *const _ as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        if build >= 22000 {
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

/// 仅在 UI 线程自身调用：将主窗口拉回前台（绝不跨线程调用同步 ShowWindow / SetForegroundWindow）
pub fn bring_editor_to_foreground_on_ui_thread(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let h = hwnd as HWND;
        ShowWindow(h, SW_SHOW);
        ShowWindow(h, SW_RESTORE);
        SetForegroundWindow(h);
    }
}

/// 跨线程异步唤醒 UI 窗口：使用 ShowWindowAsync（纯投递不等待），彻底杜绝跨线程 SendMessage 死锁
fn wake_editor_window_async(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = ShowWindowAsync(hwnd as HWND, SW_SHOWNORMAL);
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
    shutdown_requested: Arc<AtomicBool>,
    exited: Arc<(Mutex<bool>, Condvar)>,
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
        let shutdown_requested = Arc::new(AtomicBool::new(false));
        let exited = Arc::new((Mutex::new(false), Condvar::new()));
        let status = Arc::new(Mutex::new(EngineStatus::default()));
        let egui_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));

        let host_clone = host_hwnd.clone();
        let editor_clone = editor_hwnd.clone();
        let fq_clone = force_quit.clone();
        let sr_clone = shutdown_requested.clone();
        let exited_clone = exited.clone();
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
                sr_clone,
                status_clone,
                ctx_clone,
            );
            let (lock, cvar) = &*exited_clone;
            if let Ok(mut done) = lock.lock() {
                *done = true;
                cvar.notify_all();
            }
        });

        Self {
            cmd_tx,
            tray_rx,
            host_hwnd,
            editor_hwnd,
            force_quit,
            shutdown_requested,
            exited,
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
        self.shutdown_requested.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(EngineCommand::Shutdown);
        let h = self.host_hwnd.load(Ordering::SeqCst);
        if h != 0 {
            unsafe {
                // 先异步取消可能正在打开的托盘右键菜单，再通知消息循环退出，杜绝退出卡死
                PostMessageW(h as HWND, WM_CANCELMODE, 0, 0);
                PostMessageW(h as HWND, WM_ENGINE_CMD, 0, 0);
            }
        }
        if let Some(jh) = self.join_handle.take() {
            // 限时等待后台线程干净销毁叠加层与托盘图标（通常 < 20ms），避免极端 OS 异常卡死 UI
            let (lock, cvar) = &*self.exited;
            let deadline = Instant::now() + Duration::from_millis(2000);
            let mut finished = false;
            if let Ok(mut done) = lock.lock() {
                while !*done {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    let rem = deadline - now;
                    match cvar.wait_timeout(done, rem) {
                        Ok((guard, _)) => done = guard,
                        Err(poisoned) => {
                            done = poisoned.into_inner().0;
                            break;
                        }
                    }
                }
                finished = *done;
            }
            if finished {
                let _ = jh.join();
            }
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
enum DesktopTopology {
    #[default]
    SingleProgman,
    /// Win10 / Win11 21H2–23H2 传统顶层双 WorkerW 拆分
    SplitTopLevelWorkerW,
    /// Win11 24H2 (Build 26100+) Raised Desktop：Progman 同时承载 SHELLDLL_DefView 与子级壁纸 WorkerW
    Win11RaisedProgmanChildWorkerW,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct DesktopHandles {
    /// 承载 SHELLDLL_DefView（真实桌面图标）的顶层窗口（WorkerW 或 Progman）
    defview_host: isize,
    /// 承载壁纸的独立顶层 WorkerW（仅 SplitTopLevelWorkerW 拓扑下作为独立 DWM 源注册）
    workerw_bg: isize,
    /// Win11 24H2 下位于 Progman 内部的子壁纸 WorkerW（仅用于状态识别，不可直接作 DWM 源）
    child_workerw_bg: isize,
    topology: DesktopTopology,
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
    os_env: OsEnvironment,
    capabilities: PlatformCapabilities,
    renderer: DesktopRenderer,
    host_hwnd: HWND,
    tray_icon_active: HICON,
    tray_icon_paused: HICON,
    tray_added: bool,
    hotkeys_registered: bool,
    desktop: DesktopHandles,
    monitors: Vec<MonitorInfo>,
    overlays: Vec<MonitorOverlay>,
    scratch_bgra: Vec<u8>,
    cmd_rx: mpsc::Receiver<EngineCommand>,
    tray_tx: mpsc::Sender<TrayEvent>,
    editor_hwnd: Arc<AtomicIsize>,
    force_quit: Arc<AtomicBool>,
    shutdown_requested: Arc<AtomicBool>,
    status: Arc<Mutex<EngineStatus>>,
    egui_ctx: Arc<Mutex<Option<egui::Context>>>,
    last_clock_sec: u32,
    last_clock_min: u32,
    last_rendered_scene: Option<ScenePreset>,
    live_png_path: Option<String>,
}

struct TrayMenuSnapshot {
    host_hwnd: HWND,
    enabled: bool,
    local_view_mode: LocalViewMode,
    active_scene_id: String,
    scenes: Vec<(String, String)>,
}

thread_local! {
    static ENGINE_STATE: RefCell<Option<EngineState>> = const { RefCell::new(None) };
    static IN_MODAL_MENU: Cell<bool> = const { Cell::new(false) };
}

static Z_UPDATE_DEPTH: AtomicUsize = AtomicUsize::new(0);

fn with_z_update<F: FnOnce()>(f: F) {
    Z_UPDATE_DEPTH.fetch_add(1, Ordering::SeqCst);
    f();
    Z_UPDATE_DEPTH.fetch_sub(1, Ordering::SeqCst);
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
    shutdown_requested: Arc<AtomicBool>,
    status: Arc<Mutex<EngineStatus>>,
    egui_ctx: Arc<Mutex<Option<egui::Context>>>,
) {
    unsafe {
        if shutdown_requested.load(Ordering::SeqCst) {
            return;
        }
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

        // 注册 TaskbarCreated 广播消息：explorer.exe 重启后自动复活托盘图标与桌面绑定
        let tb_msg = RegisterWindowMessageW(to_wide_null("TaskbarCreated").as_ptr());
        WM_TASKBAR_CREATED.store(tb_msg, Ordering::SeqCst);

        let os_env = detect_os_environment();
        let capabilities = capabilities_for_env(&os_env);
        let tray_icon_active = create_tray_hicon(true);
        let tray_icon_paused = create_tray_hicon(false);
        let monitors = enumerate_monitors();
        let desktop = find_desktop_handles(true, (76, 100));

        let mut init_state = EngineState {
            config: initial_config,
            os_env,
            capabilities,
            renderer: DesktopRenderer::new(shared_font),
            host_hwnd,
            tray_icon_active,
            tray_icon_paused,
            tray_added: false,
            hotkeys_registered: false,
            desktop,
            monitors,
            overlays: Vec::new(),
            scratch_bgra: Vec::new(),
            cmd_rx,
            tray_tx,
            editor_hwnd,
            force_quit,
            shutdown_requested: shutdown_requested.clone(),
            status,
            egui_ctx,
            last_clock_sec: 99,
            last_clock_min: 99,
            last_rendered_scene: None,
            live_png_path: None,
        };

        init_state.setup_tray();
        init_state.sync_hotkeys();
        init_state.sync_overlays(true);

        ENGINE_STATE.with(|slot| *slot.borrow_mut() = Some(init_state));
        IN_MODAL_MENU.with(|flag| flag.set(false));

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

        // 若启动期间已收到退出信号，直接跳过 GetMessageW 避免启动竞态永久等待
        if !shutdown_requested.load(Ordering::SeqCst) {
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if shutdown_requested.load(Ordering::SeqCst) {
                    break;
                }
            }
        }

        // 优雅清理所有资源，确保 100% 恢复原系统桌面状态
        KillTimer(host_hwnd, TIMER_GUARD_ID);
        KillTimer(host_hwnd, TIMER_CLOCK_ID);
        if !fg_hook.is_null() {
            UnhookWinEvent(fg_hook);
        }
        IN_MODAL_MENU.with(|flag| flag.set(false));
        let final_state = ENGINE_STATE.with(|slot| slot.borrow_mut().take());
        if let Some(mut state) = final_state {
            state.unregister_hotkeys();
            state.destroy_all_overlays();
            state.remove_tray();
            if !state.tray_icon_active.is_null() {
                DestroyIcon(state.tray_icon_active);
            }
            if !state.tray_icon_paused.is_null() {
                DestroyIcon(state.tray_icon_paused);
            }
        }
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

    unsafe fn sync_hotkeys(&mut self) {
        let want = self.config.global_hotkeys_enabled;
        if want == self.hotkeys_registered {
            return;
        }
        if want {
            let mods = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
            // Ctrl+Alt+Shift+D (0x44) 切换隐身；Ctrl+Alt+Shift+N (0x4E) 轮切方案
            let ok1 = RegisterHotKey(self.host_hwnd, HOTKEY_TOGGLE_ENABLED, mods, 0x44) != 0;
            let ok2 = RegisterHotKey(self.host_hwnd, HOTKEY_NEXT_SCENE, mods, 0x4E) != 0;
            self.hotkeys_registered = ok1 || ok2;
        } else {
            self.unregister_hotkeys();
        }
    }

    unsafe fn unregister_hotkeys(&mut self) {
        if self.hotkeys_registered {
            let _ = UnregisterHotKey(self.host_hwnd, HOTKEY_TOGGLE_ENABLED);
            let _ = UnregisterHotKey(self.host_hwnd, HOTKEY_NEXT_SCENE);
            self.hotkeys_registered = false;
        }
    }

    unsafe fn handle_hotkey(&mut self, hotkey_id: i32) {
        match hotkey_id {
            HOTKEY_TOGGLE_ENABLED => {
                self.config.enabled = !self.config.enabled;
                let _ = self.config.save();
                self.sync_overlays(false);
                self.send_tray_event(TrayEvent::SetEnabled(self.config.enabled));
            }
            HOTKEY_NEXT_SCENE => {
                if let Some(next_id) = self.config.cycle_next_scene() {
                    let _ = self.config.save();
                    self.sync_overlays(true);
                    self.send_tray_event(TrayEvent::SwitchScene(next_id));
                }
            }
            _ => {}
        }
    }

    fn export_live_png(&mut self, scene: &ScenePreset) {
        let (w, h) = self
            .monitors
            .first()
            .map(|m| (m.width.clamp(640, 3840) as u32, m.height.clamp(360, 2160) as u32))
            .unwrap_or((1920, 1080));
        let pm = self.renderer.render_scene(scene, w, h);
        let rgba = DesktopRenderer::pixmap_to_rgba(&pm);
        let out_path = AppConfig::config_dir().join("live_fake_desktop.png");
        let _ = std::fs::create_dir_all(AppConfig::config_dir());
        if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
            let tmp = out_path.with_extension("png.tmp");
            if img.save(&tmp).is_ok() && std::fs::rename(&tmp, &out_path).is_err() {
                let _ = img.save(&out_path);
                let _ = std::fs::remove_file(&tmp);
            }
            self.live_png_path = Some(out_path.to_string_lossy().to_string());
        }
    }

    unsafe fn sync_overlays(&mut self, force_redraw: bool) {
        self.setup_tray();
        self.sync_hotkeys();
        self.monitors = enumerate_monitors();
        let new_desktop = find_desktop_handles(true, self.desktop.icon_grid_px);
        let desktop_changed = new_desktop != self.desktop;
        self.desktop = new_desktop;

        // 老版 Windows 10 (< Build 19041) 不支持 WDA_EXCLUDEFROMCAPTURE，安全降级为实时 PNG 联动，绝不挂出黑屏墙
        if !self.capabilities.native_dual_view_stealth {
            self.destroy_all_overlays();
            if self.config.enabled {
                let sc = self.config.active_scene().clone();
                if force_redraw || self.last_rendered_scene.as_ref() != Some(&sc) {
                    self.export_live_png(&sc);
                    self.last_rendered_scene = Some(sc);
                }
            }
            self.publish_status();
            return;
        }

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
            if self.config.sync_live_png {
                self.export_live_png(&active_scene);
            }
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

        const MAX_Z_WALK: usize = 2048;

        with_z_update(|| {
            // 检测 desk 是否处于任意假桌面窗口上方（例如刚按了 Win+D）
            let mut desk_is_above_fake = false;
            if let Some(first) = self.overlays.first() {
                let mut cur = GetWindow(first.fake_hwnd, GW_HWNDPREV);
                let mut steps = 0usize;
                while !cur.is_null() && steps < MAX_Z_WALK {
                    if cur == desk {
                        desk_is_above_fake = true;
                        break;
                    }
                    cur = GetWindow(cur, GW_HWNDPREV);
                    steps += 1;
                }
            }

            if desk_is_above_fake {
                // Win+D 状态：把所有 mirror/fake 精准插到 desk 正上方（若 desk 已在最顶则用 HWND_TOP = null）
                let mut insert_after = GetWindow(desk, GW_HWNDPREV);
                let mut skip_steps = 0usize;
                while !insert_after.is_null()
                    && self.is_own_overlay(insert_after)
                    && skip_steps < MAX_Z_WALK
                {
                    insert_after = GetWindow(insert_after, GW_HWNDPREV);
                    skip_steps += 1;
                }
                let mut anchor = insert_after;
                for ov in &self.overlays {
                    if anchor == ov.mirror_hwnd {
                        anchor = null_mut();
                    }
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
                    // 检查 mirror 下方是否紧跟 fake（跳过不可见窗口，限制步数防止并发 Z 变动死循环）
                    let mut cur = GetWindow(ov.mirror_hwnd, GW_HWNDNEXT);
                    let mut saw_fake = false;
                    let mut steps = 0usize;
                    while !cur.is_null() && steps < MAX_Z_WALK {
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
                        steps += 1;
                    }
                    if !saw_fake {
                        need_fix = true;
                    }
                    // 检查 fake 下方是否还有普通应用窗口（应当只有同组假桌面、WorkerW/Progman）
                    let mut cur2 = GetWindow(ov.fake_hwnd, GW_HWNDNEXT);
                    let mut steps2 = 0usize;
                    while !cur2.is_null() && steps2 < MAX_Z_WALK {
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
                        steps2 += 1;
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
        if self.shutdown_requested.load(Ordering::SeqCst) {
            PostQuitMessage(0);
            return;
        }
        if !self.config.enabled {
            return;
        }
        // 定时巡检仅探测桌面窗口句柄变化（避免每 500ms 跨进程 SendMessage 查询图标间距）
        let cur_desk = find_desktop_handles(false, self.desktop.icon_grid_px);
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

    fn snapshot_tray_menu(&self) -> TrayMenuSnapshot {
        TrayMenuSnapshot {
            host_hwnd: self.host_hwnd,
            enabled: self.config.enabled,
            local_view_mode: self.config.local_view_mode,
            active_scene_id: self.config.active_scene_id.clone(),
            scenes: self
                .config
                .scenes
                .iter()
                .map(|sc| (sc.id.clone(), sc.name.clone()))
                .collect(),
        }
    }

    unsafe fn handle_tray_menu_command(&mut self, cmd: u32) {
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
                // 立即撤下所有假桌面叠加层并移除托盘图标，再异步通知 UI 退出并结束引擎线程，
                // 彻底杜绝跨线程 ShowWindow <-> jh.join() 互等死锁！
                self.destroy_all_overlays();
                self.remove_tray();
                self.force_quit.store(true, Ordering::SeqCst);
                self.shutdown_requested.store(true, Ordering::SeqCst);
                self.send_tray_event(TrayEvent::QuitApp);
                let hwnd = self.editor_hwnd.load(Ordering::SeqCst);
                if hwnd != 0 {
                    let h = hwnd as HWND;
                    let was_hidden = IsWindowVisible(h) == 0;
                    PostMessageW(h, WM_CLOSE, 0, 0);
                    if was_hidden {
                        // 最小化异步唤醒隐藏窗口（不在屏幕闪现、不触发 OBS 黑框）
                        let _ = ShowWindowAsync(h, SW_SHOWMINNOACTIVE);
                        // 兜底守护：所有叠加层与托盘均已 100% 清理完毕，若隐藏态 eframe 未触发退出则 1s 后干净收尾
                        thread::spawn(|| {
                            thread::sleep(Duration::from_millis(1000));
                            std::process::exit(0);
                        });
                    }
                }
                PostQuitMessage(0);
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
        // 仅做异步 ShowWindowAsync + 发送事件，所有同步焦点与 WDA 刷新均交由 UI 线程自身完成
        wake_editor_window_async(hwnd);
        self.send_tray_event(TrayEvent::ShowEditor);
    }

    fn send_tray_event(&self, ev: TrayEvent) {
        let _ = self.tray_tx.send(ev);
        // 先克隆并释放锁再调用 request_repaint，避免持锁回调外部框架
        let ctx_opt = self.egui_ctx.lock().ok().and_then(|g| g.clone());
        if let Some(ctx) = ctx_opt {
            ctx.request_repaint();
        }
    }

    fn publish_status(&self) {
        if let Ok(mut st) = self.status.lock() {
            st.os_env = self.os_env.clone();
            st.capabilities = self.capabilities.clone();
            st.monitors = self.monitors.clone();
            st.active_overlay_count = self.overlays.len();
            st.desktop_detected = self.desktop.defview_host != 0;
            st.desktop_icon_grid_px = self.desktop.icon_grid_px;
            st.live_png_path = self.live_png_path.clone();
            st.hotkeys_registered = self.hotkeys_registered;
            st.desktop_desc = if !self.capabilities.native_dual_view_stealth {
                format!(
                    "{} · 兼容降级模式（不支持 WDA 反录屏，建议使用独立投影/PNG 联动）",
                    self.os_env.os_name
                )
            } else if self.desktop.defview_host == 0 {
                "未检测到 Windows 桌面图标宿主窗口".into()
            } else {
                match self.desktop.topology {
                    DesktopTopology::SplitTopLevelWorkerW => format!(
                        "已锁定双层桌面（壁纸 0x{:X} + 图标 0x{:X}）",
                        self.desktop.workerw_bg as usize, self.desktop.defview_host as usize
                    ),
                    DesktopTopology::Win11RaisedProgmanChildWorkerW => format!(
                        "已锁定 Win11 24H2 融合桌面（Progman 0x{:X} + 子壁纸 0x{:X}）",
                        self.desktop.defview_host as usize,
                        self.desktop.child_workerw_bg as usize
                    ),
                    DesktopTopology::SingleProgman => format!(
                        "已锁定单层融合桌面（0x{:X}）",
                        self.desktop.defview_host as usize
                    ),
                }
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

unsafe fn find_desktop_handles(
    query_icon_grid: bool,
    fallback_grid: (i32, i32),
) -> DesktopHandles {
    struct Search {
        defview_host: HWND,
        workerw_bg: HWND,
        child_workerw_bg: HWND,
        topology: DesktopTopology,
    }
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let s = &mut *(lparam as *mut Search);
        let cls = get_class_name(hwnd);
        if cls == "WorkerW" || cls == "Progman" {
            let def =
                FindWindowExW(hwnd, null_mut(), to_wide_null("SHELLDLL_DefView").as_ptr(), null());
            if !def.is_null() {
                s.defview_host = hwnd;
                if cls == "WorkerW" {
                    // 传统 Win10 / Win11 21H2–23H2 顶层双 WorkerW 拆分
                    let next_w =
                        FindWindowExW(null_mut(), hwnd, to_wide_null("WorkerW").as_ptr(), null());
                    if !next_w.is_null() && IsWindowVisible(next_w) != 0 {
                        let mut r1: RECT = std::mem::zeroed();
                        let mut r2: RECT = std::mem::zeroed();
                        GetWindowRect(hwnd, &mut r1);
                        GetWindowRect(next_w, &mut r2);
                        if (r2.right - r2.left) >= (r1.right - r1.left) / 2 {
                            s.workerw_bg = next_w;
                            s.topology = DesktopTopology::SplitTopLevelWorkerW;
                        }
                    }
                } else {
                    // Win11 24H2 (Build 26100+) Raised Desktop：壁纸 WorkerW 为 Progman 子窗口
                    let child_w =
                        FindWindowExW(hwnd, null_mut(), to_wide_null("WorkerW").as_ptr(), null());
                    if !child_w.is_null() {
                        s.child_workerw_bg = child_w;
                        s.topology = DesktopTopology::Win11RaisedProgmanChildWorkerW;
                    } else {
                        s.topology = DesktopTopology::SingleProgman;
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
        child_workerw_bg: null_mut(),
        topology: DesktopTopology::SingleProgman,
    };
    EnumWindows(Some(enum_cb), &mut s as *mut _ as LPARAM);

    if s.defview_host.is_null() {
        let progman = FindWindowW(to_wide_null("Progman").as_ptr(), null());
        s.defview_host = progman;
        if !progman.is_null() {
            let child_w =
                FindWindowExW(progman, null_mut(), to_wide_null("WorkerW").as_ptr(), null());
            if !child_w.is_null() {
                s.child_workerw_bg = child_w;
                s.topology = DesktopTopology::Win11RaisedProgmanChildWorkerW;
            }
        }
    }

    let mut rc: RECT = std::mem::zeroed();
    let mut icon_grid_px = fallback_grid;
    if !s.defview_host.is_null() {
        GetWindowRect(s.defview_host, &mut rc);
        if query_icon_grid {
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
                    // 使用带 80ms 超时的 SendMessageTimeoutW + SMTO_ABORTIFHUNG，
                    // 绝不因 explorer.exe 短暂卡顿或外壳扩展阻塞而拖死引擎线程！
                    let mut packed: usize = 0;
                    let ok = SendMessageTimeoutW(
                        lv,
                        0x1033,
                        0,
                        0,
                        SMTO_ABORTIFHUNG | SMTO_NORMAL,
                        80,
                        &mut packed,
                    );
                    if ok != 0 {
                        let cx = (packed & 0xFFFF) as i32;
                        let cy = ((packed >> 16) & 0xFFFF) as i32;
                        if (48..=220).contains(&cx) && (60..=240).contains(&cy) {
                            icon_grid_px = (cx, cy);
                        }
                    }
                }
            }
        }
    }

    DesktopHandles {
        defview_host: s.defview_host as isize,
        workerw_bg: s.workerw_bg as isize,
        child_workerw_bg: s.child_workerw_bg as isize,
        topology: s.topology,
        icon_grid_px,
        desktop_left: rc.left,
        desktop_top: rc.top,
    }
}

unsafe fn show_tray_menu_modal(snap: &TrayMenuSnapshot) -> u32 {
    let hmenu = CreatePopupMenu();
    if hmenu.is_null() {
        return 0;
    }
    let add_item = |menu: *mut c_void, flags: u32, id: usize, text: &str| {
        let w = to_wide_null(text);
        AppendMenuW(menu, flags, id, w.as_ptr());
    };

    add_item(hmenu, MF_STRING, CMD_OPEN_UI as usize, "打开假桌面控制台 / 编辑器");
    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

    let en_flag = if snap.enabled {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    add_item(hmenu, en_flag, CMD_TOGGLE_ENABLED as usize, "启用录屏隐身假桌面");

    let full_flag = if snap.local_view_mode == LocalViewMode::FullRealDesktop {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    let over_flag = if snap.local_view_mode == LocalViewMode::RealIconsOverFake {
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

    let sub = CreatePopupMenu();
    if !sub.is_null() {
        for (idx, (id, name)) in snap.scenes.iter().enumerate() {
            let fl = if *id == snap.active_scene_id {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            add_item(sub, fl, (CMD_PRESET_BASE as usize) + idx, name);
        }
        let sub_title = to_wide_null("切换假桌面方案");
        AppendMenuW(hmenu, MF_POPUP, sub as usize, sub_title.as_ptr());
    }

    AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    add_item(hmenu, MF_STRING, CMD_QUIT as usize, "彻底退出 DeskCloak");

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(snap.host_hwnd);
    let cmd = TrackPopupMenu(
        hmenu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        snap.host_hwnd,
        null(),
    ) as u32;
    // 微软 KB135788：托盘弹出菜单结束后必须补发 WM_NULL，确保下次点击外部可正常收起菜单
    PostMessageW(snap.host_hwnd, WM_NULL, 0, 0);
    DestroyMenu(hmenu);
    cmd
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
    if IN_MODAL_MENU.with(Cell::get) {
        return;
    }
    ENGINE_STATE.with(|slot| {
        if let Ok(guard) = slot.try_borrow() {
            if let Some(state) = guard.as_ref() {
                state.enforce_z_order();
            }
        }
    });
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let tb_msg = WM_TASKBAR_CREATED.load(Ordering::SeqCst);
    if tb_msg != 0 && msg == tb_msg {
        // explorer.exe 重启广播：立即重建系统托盘图标并重新锁定桌面层
        ENGINE_STATE.with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                if let Some(state) = guard.as_mut() {
                    state.tray_added = false;
                    state.destroy_all_overlays();
                    state.sync_overlays(true);
                }
            }
        });
        return 0;
    }

    match msg {
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if !IN_MODAL_MENU.with(Cell::get) {
                ENGINE_STATE.with(|slot| {
                    if let Ok(mut guard) = slot.try_borrow_mut() {
                        if let Some(state) = guard.as_mut() {
                            state.sync_overlays(true);
                        }
                    }
                });
            }
            0
        }
        WM_POWERBROADCAST => {
            if (wparam == PBT_APMRESUMEAUTOMATIC || wparam == PBT_APMRESUMESUSPEND)
                && !IN_MODAL_MENU.with(Cell::get)
            {
                // 系统休眠/睡眠唤醒后 DWM Thumbnail 可能失效，强制完整重建叠加层
                ENGINE_STATE.with(|slot| {
                    if let Ok(mut guard) = slot.try_borrow_mut() {
                        if let Some(state) = guard.as_mut() {
                            state.destroy_all_overlays();
                            state.sync_overlays(true);
                        }
                    }
                });
            }
            1
        }
        WM_HOTKEY => {
            if !IN_MODAL_MENU.with(Cell::get) {
                ENGINE_STATE.with(|slot| {
                    if let Ok(mut guard) = slot.try_borrow_mut() {
                        if let Some(state) = guard.as_mut() {
                            state.handle_hotkey(wparam as i32);
                        }
                    }
                });
            }
            0
        }
        WM_ENGINE_CMD => {
            if IN_MODAL_MENU.with(Cell::get) {
                let want_quit = ENGINE_STATE.with(|slot| {
                    slot.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| s.shutdown_requested.load(Ordering::SeqCst)))
                        .unwrap_or(false)
                });
                if want_quit {
                    EndMenu();
                    PostMessageW(hwnd, WM_CANCELMODE, 0, 0);
                }
                return 0;
            }
            ENGINE_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        state.drain_commands();
                    }
                }
            });
            0
        }
        WM_SHOW_EDITOR_EXTERNAL => {
            ENGINE_STATE.with(|slot| {
                if let Ok(guard) = slot.try_borrow() {
                    if let Some(state) = guard.as_ref() {
                        state.notify_show_editor();
                    }
                }
            });
            0
        }
        WM_TIMER => {
            if IN_MODAL_MENU.with(Cell::get) {
                let want_quit = ENGINE_STATE.with(|slot| {
                    slot.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| s.shutdown_requested.load(Ordering::SeqCst)))
                        .unwrap_or(false)
                });
                if want_quit {
                    EndMenu();
                    PostMessageW(hwnd, WM_CANCELMODE, 0, 0);
                }
                return 0;
            }
            ENGINE_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        if wparam == TIMER_GUARD_ID {
                            state.tick_guard();
                        } else if wparam == TIMER_CLOCK_ID {
                            state.tick_clock();
                        }
                    }
                }
            });
            0
        }
        WM_TRAY_ICON => {
            let mouse_msg = (lparam as u32) & 0xFFFF;
            if mouse_msg == WM_LBUTTONUP || mouse_msg == WM_LBUTTONDBLCLK {
                ENGINE_STATE.with(|slot| {
                    if let Ok(guard) = slot.try_borrow() {
                        if let Some(state) = guard.as_ref() {
                            state.notify_show_editor();
                        }
                    }
                });
            } else if mouse_msg == WM_RBUTTONUP {
                if IN_MODAL_MENU.with(Cell::get) {
                    return 0;
                }
                // 先拍快照并释放 RefCell 借用，再弹出模态菜单，彻底杜绝 TrackPopupMenu 重入 UB
                let snap = ENGINE_STATE.with(|slot| {
                    slot.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| s.snapshot_tray_menu()))
                });
                if let Some(snap) = snap {
                    IN_MODAL_MENU.with(|flag| flag.set(true));
                    let cmd = show_tray_menu_modal(&snap);
                    IN_MODAL_MENU.with(|flag| flag.set(false));

                    ENGINE_STATE.with(|slot| {
                        if let Ok(mut guard) = slot.try_borrow_mut() {
                            if let Some(state) = guard.as_mut() {
                                if cmd != 0 {
                                    state.handle_tray_menu_command(cmd);
                                }
                                // 菜单期间堆积的指令/退出请求在此统一补齐处理
                                if !state.shutdown_requested.load(Ordering::SeqCst) {
                                    state.drain_commands();
                                } else {
                                    PostQuitMessage(0);
                                }
                            }
                        }
                    });
                }
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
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
            if Z_UPDATE_DEPTH.load(Ordering::SeqCst) == 0 {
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
            if Z_UPDATE_DEPTH.load(Ordering::SeqCst) == 0 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_windows_os_detection_and_real_build() {
        let env = detect_os_environment();
        assert_eq!(env.platform, PlatformKind::Windows);
        assert!(
            env.windows_build.unwrap_or(0) >= 10240,
            "RtlGetVersion must return a real Windows build number, got {:?}",
            env.windows_build
        );
        assert!(env.os_name.contains("Build "));
        let caps = capabilities_for_env(&env);
        assert!(caps.standalone_projection_window);
        assert!(caps.live_png_export_bridge);
    }

    #[test]
    fn test_engine_rapid_start_and_shutdown_never_deadlocks() {
        // 连续多轮极速启动后立即关闭（含 0ms 启动竞态），校验绝不发生退出死锁
        for delay_ms in [0u64, 5, 30, 120] {
            let cfg = AppConfig {
                enabled: false,
                ..Default::default()
            };
            let t0 = Instant::now();
            let mut engine = OverlayEngineHandle::start(cfg, None);
            if delay_ms > 0 {
                std::thread::sleep(Duration::from_millis(delay_ms));
            }
            engine.shutdown();
            let elapsed = t0.elapsed();
            assert!(
                elapsed < Duration::from_millis(2500),
                "engine shutdown hung (delay={delay_ms}ms, elapsed={elapsed:?})"
            );
        }
    }
}
