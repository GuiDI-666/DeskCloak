use crate::model::{AppConfig, LocalViewMode};
use std::path::Path;

mod windows;
pub use self::windows::*;

/// 运行时 Windows 版本与桌面环境探测结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsEnvironment {
    pub os_name: String,
    pub os_version: String,
    pub windows_build: u32,
    pub desktop_env: String,
}

impl Default for OsEnvironment {
    fn default() -> Self {
        Self {
            os_name: "Windows".into(),
            os_version: String::new(),
            windows_build: 19041,
            desktop_env: "Windows Shell (DWM)".into(),
        }
    }
}

/// 各 Windows 版本能力矩阵（由 OsEnvironment 推导，供引擎降级策略与诊断面板共同消费）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformCapabilities {
    /// 是否支持零切换双视角隐身（本机看真桌面、录屏看假桌面）
    pub native_dual_view_stealth: bool,
    /// 控制台窗口自身是否支持系统级反录屏（Win10 2004+ WDA_EXCLUDEFROMCAPTURE）
    pub capture_excluded_console: bool,
    /// 是否支持自动同步导出高清 PNG 给 OBS 图像源联动
    pub live_png_export_bridge: bool,
    /// 是否支持独立无边框假桌面投影窗口（OBS 窗口采集兼容模式）
    pub standalone_projection_window: bool,
    /// 是否支持原生系统托盘常驻与重启自愈
    pub native_system_tray: bool,
    /// 是否支持系统级全局快捷键
    pub global_hotkeys: bool,
    /// 面向用户的系统版本兼容提示
    pub notes: Vec<String>,
}

/// 根据探测到的 Windows Build 推导能力矩阵（纯逻辑，便于覆盖全版本单测）
pub fn capabilities_for_env(env: &OsEnvironment) -> PlatformCapabilities {
    let build = env.windows_build;
    let supports_wda = build >= 19041;
    let is_win11 = build >= 22000;
    let is_win11_24h2 = build >= 26100;
    let mut notes = Vec::new();
    if supports_wda {
        notes.push(
            "支持 WDA_EXCLUDEFROMCAPTURE + DWM 零拷贝镜像，可实现零切换双视角隐身。".into(),
        );
    } else {
        notes.push(format!(
            "当前 Windows Build {build} 低于 19041（Win10 2004），系统不支持无黑框反录屏；已自动启用安全降级，建议使用「独立投影窗口」或 OBS 图像源联动。"
        ));
    }
    if is_win11_24h2 {
        notes.push(
            "已启用 Windows 11 24H2+ Raised Desktop（Progman 子 WorkerW）兼容拓扑。".into(),
        );
    } else if is_win11 {
        notes.push("已启用 Windows 11 原生标题栏联动与托盘重开防黑屏保护。".into());
    } else if build >= 18362 {
        notes.push("已启用 Windows 10 深浅色标题栏分级兼容模式。".into());
    }
    PlatformCapabilities {
        native_dual_view_stealth: supports_wda,
        capture_excluded_console: supports_wda,
        live_png_export_bridge: true,
        standalone_projection_window: true,
        native_system_tray: true,
        global_hotkeys: true,
        notes,
    }
}

/// 显示器物理拓扑信息
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// 从本机真实桌面读取的原生图标网格像素间距 (cx, cy)，默认 (76, 100)
    pub desktop_icon_grid_px: (i32, i32),
    /// 运行时探测到的系统环境信息
    pub os_env: OsEnvironment,
    /// 实时推导的系统能力矩阵
    pub capabilities: PlatformCapabilities,
    /// 最近一次同步导出的实时假桌面 PNG 路径（用于 OBS 图像源联动）
    pub live_png_path: Option<String>,
    /// 系统全局快捷键是否注册成功
    pub hotkeys_registered: bool,
}

impl Default for EngineStatus {
    fn default() -> Self {
        let os_env = OsEnvironment::default();
        let capabilities = capabilities_for_env(&os_env);
        Self {
            monitors: Vec::new(),
            active_overlay_count: 0,
            desktop_detected: false,
            desktop_desc: String::new(),
            desktop_icon_grid_px: (76, 100),
            os_env,
            capabilities,
            live_png_path: None,
            hotkeys_registered: false,
        }
    }
}

/// 后台托盘 / 快捷键向 UI 发出的回调事件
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

/// 按 Windows 真实版本号 (major, minor, build) 生成精准中文系统名称（供 RtlGetVersion 使用）
pub fn classify_windows_version(major: u32, minor: u32, build: u32) -> (String, String) {
    let ver = format!("{major}.{minor}.{build}");
    let name = if major == 10 && build >= 26100 {
        format!("Windows 11 24H2+ (Build {build})")
    } else if major == 10 && build >= 22631 {
        format!("Windows 11 23H2 (Build {build})")
    } else if major == 10 && build >= 22621 {
        format!("Windows 11 22H2 (Build {build})")
    } else if major == 10 && build >= 22000 {
        format!("Windows 11 21H2 (Build {build})")
    } else if major == 10 && build >= 19045 {
        format!("Windows 10 22H2 (Build {build})")
    } else if major == 10 && build >= 19044 {
        format!("Windows 10 21H2 (Build {build})")
    } else if major == 10 && build >= 19041 {
        format!("Windows 10 2004+ (Build {build})")
    } else if major == 10 && build >= 18362 {
        format!("Windows 10 1903/1909 (Build {build})")
    } else if major == 10 && build >= 17763 {
        format!("Windows 10 1809 (Build {build})")
    } else if major == 10 {
        format!("Windows 10 (Build {build})")
    } else {
        format!("Windows {major}.{minor} (Build {build})")
    };
    (name, ver)
}

/// 在 Windows 资源管理器中打开指定目录（供「配置目录」按钮使用）
pub fn open_directory_in_file_manager(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
}

#[cfg(test)]
mod windows_compat_tests {
    use super::*;

    #[test]
    fn test_capabilities_matrix_across_windows_builds() {
        let win11_24h2 = OsEnvironment {
            os_name: "Windows 11 24H2+ (Build 26100)".into(),
            os_version: "10.0.26100".into(),
            windows_build: 26100,
            desktop_env: "Windows 11 24H2+ Raised Shell (DWM)".into(),
        };
        let cap_24h2 = capabilities_for_env(&win11_24h2);
        assert!(cap_24h2.native_dual_view_stealth);
        assert!(cap_24h2.capture_excluded_console);
        assert!(cap_24h2.notes.iter().any(|n| n.contains("24H2")));

        let win10_22h2 = OsEnvironment {
            os_name: "Windows 10 22H2 (Build 19045)".into(),
            os_version: "10.0.19045".into(),
            windows_build: 19045,
            desktop_env: "Windows 10 Shell (DWM)".into(),
        };
        let cap_10 = capabilities_for_env(&win10_22h2);
        assert!(cap_10.native_dual_view_stealth);
        assert!(cap_10.capture_excluded_console);

        let old_win10 = OsEnvironment {
            os_name: "Windows 10 1903/1909 (Build 18363)".into(),
            os_version: "10.0.18363".into(),
            windows_build: 18363,
            desktop_env: "Windows 10 Shell (DWM)".into(),
        };
        let cap_old = capabilities_for_env(&old_win10);
        assert!(!cap_old.native_dual_view_stealth);
        assert!(!cap_old.capture_excluded_console);
        assert!(cap_old.standalone_projection_window);
        assert!(cap_old.live_png_export_bridge);
    }

    #[test]
    fn test_classify_windows_version_generations() {
        assert!(classify_windows_version(10, 0, 26100).0.contains("Windows 11 24H2+"));
        assert!(classify_windows_version(10, 0, 22631).0.contains("Windows 11 23H2"));
        assert!(classify_windows_version(10, 0, 22621).0.contains("Windows 11 22H2"));
        assert!(classify_windows_version(10, 0, 22000).0.contains("Windows 11 21H2"));
        assert!(classify_windows_version(10, 0, 19045).0.contains("Windows 10 22H2"));
        assert!(classify_windows_version(10, 0, 18363).0.contains("1903/1909"));
        assert!(classify_windows_version(10, 0, 17763).0.contains("1809"));
        assert!(classify_windows_version(6, 3, 9600).0.contains("Windows 6.3"));
    }
}
