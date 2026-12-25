use crate::model::{AppConfig, LocalViewMode};
use std::path::Path;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use self::windows::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::*;

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
mod linux;
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
pub use self::linux::*;

/// 运行平台类型
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformKind {
    Windows,
    MacOs,
    Linux,
    Other,
}

impl PlatformKind {
    #[allow(dead_code)]
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::MacOs => "macOS",
            Self::Linux => "Linux",
            Self::Other => "其他桌面系统",
        }
    }
}

/// Linux 桌面显示服务器会话类型
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxSessionKind {
    X11,
    Wayland,
    Unknown,
}

impl LinuxSessionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::X11 => "X11",
            Self::Wayland => "Wayland",
            Self::Unknown => "未知会话",
        }
    }
}

/// 运行时操作系统与桌面环境探测结果
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsEnvironment {
    pub platform: PlatformKind,
    pub os_name: String,
    pub os_version: String,
    pub windows_build: Option<u32>,
    pub linux_session: Option<LinuxSessionKind>,
    pub desktop_env: String,
}

impl Default for OsEnvironment {
    fn default() -> Self {
        Self {
            platform: PlatformKind::Other,
            os_name: "Unknown OS".into(),
            os_version: String::new(),
            windows_build: None,
            linux_session: None,
            desktop_env: String::new(),
        }
    }
}

/// 各平台/各系统版本能力矩阵（由 OsEnvironment 推导，供引擎降级策略与诊断面板共同消费）
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformCapabilities {
    /// 是否支持零切换双视角隐身（本机看真桌面、录屏看假桌面）
    pub native_dual_view_stealth: bool,
    /// 控制台窗口自身是否支持系统级反录屏（Win10 2004+ WDA / macOS NSWindowSharingNone）
    pub capture_excluded_console: bool,
    /// 是否支持桌面级底层穿透假桌面覆盖层
    pub desktop_level_overlay: bool,
    /// 是否支持自动同步导出高清 PNG 给 OBS 图像源联动
    pub live_png_export_bridge: bool,
    /// 是否支持独立无边框假桌面投影窗口（全平台 OBS 窗口采集通用模式）
    pub standalone_projection_window: bool,
    /// 是否支持原生系统托盘常驻
    pub native_system_tray: bool,
    /// 是否支持系统级全局快捷键
    pub global_hotkeys: bool,
    /// 面向用户的平台兼容提示
    pub notes: Vec<String>,
}

/// 根据探测到的系统环境推导能力矩阵（跨平台纯逻辑，所有系统均可单元测试）
pub fn capabilities_for_env(env: &OsEnvironment) -> PlatformCapabilities {
    match env.platform {
        PlatformKind::Windows => {
            let build = env.windows_build.unwrap_or(19041);
            let supports_wda = build >= 19041;
            let is_win11 = build >= 22000;
            let is_win11_24h2 = build >= 26100;
            let mut notes = Vec::new();
            if supports_wda {
                notes.push(
                    "支持 WDA_EXCLUDEFROMCAPTURE + DWM 零拷贝镜像，可实现零切换双视角隐身。"
                        .into(),
                );
            } else {
                notes.push(format!(
                    "当前 Windows Build {build} 低于 19041（Win10 2004），系统不支持无黑框反录屏；已自动启用兼容降级，建议使用「独立投影窗口」或 OBS 图像源联动。"
                ));
            }
            if is_win11_24h2 {
                notes.push(
                    "已启用 Windows 11 24H2+ Raised Desktop（Progman 子 WorkerW）兼容拓扑。"
                        .into(),
                );
            } else if is_win11 {
                notes.push("已启用 Windows 11 原生标题栏联动与托盘重开防黑屏保护。".into());
            } else if build >= 18362 {
                notes.push("已启用 Windows 10 深浅色标题栏分级兼容模式。".into());
            }
            PlatformCapabilities {
                native_dual_view_stealth: supports_wda,
                capture_excluded_console: supports_wda,
                desktop_level_overlay: true,
                live_png_export_bridge: true,
                standalone_projection_window: true,
                native_system_tray: true,
                global_hotkeys: true,
                notes,
            }
        }
        PlatformKind::MacOs => PlatformCapabilities {
            native_dual_view_stealth: false,
            capture_excluded_console: true,
            desktop_level_overlay: true,
            live_png_export_bridge: true,
            standalone_projection_window: true,
            native_system_tray: false,
            global_hotkeys: false,
            notes: vec![
                "macOS 支持通过 NSWindowSharingNone 隐藏控制台窗口，并支持独立假桌面投影窗口与实时 PNG 联动 OBS 图像源。".into(),
                "由于 macOS ScreenCaptureKit 权限隔离，推荐使用「独立投影窗口」或 OBS 图像源加载 live_fake_desktop.png。".into(),
            ],
        },
        PlatformKind::Linux => {
            let sess = env.linux_session.unwrap_or(LinuxSessionKind::Unknown);
            let mut notes = vec![format!(
                "检测到 Linux {} 会话（{}）。",
                sess.label(),
                if env.desktop_env.is_empty() {
                    "标准桌面"
                } else {
                    env.desktop_env.as_str()
                }
            )];
            if sess == LinuxSessionKind::Wayland {
                notes.push(
                    "Wayland 安全模型禁止应用跨窗口镜像真实桌面，已自动启用「独立投影窗口 + live_fake_desktop.png 实时同步」模式供 OBS 采集。".into(),
                );
            } else {
                notes.push(
                    "X11 会话已支持多屏拓扑探测，推荐使用「独立投影窗口」或 OBS 图像源加载 live_fake_desktop.png。".into(),
                );
            }
            PlatformCapabilities {
                native_dual_view_stealth: false,
                capture_excluded_console: false,
                desktop_level_overlay: false,
                live_png_export_bridge: true,
                standalone_projection_window: true,
                native_system_tray: false,
                global_hotkeys: false,
                notes,
            }
        }
        PlatformKind::Other => PlatformCapabilities {
            native_dual_view_stealth: false,
            capture_excluded_console: false,
            desktop_level_overlay: false,
            live_png_export_bridge: true,
            standalone_projection_window: true,
            native_system_tray: false,
            global_hotkeys: false,
            notes: vec!["通用兼容模式：支持独立假桌面投影窗口与高清 PNG 导出。".into()],
        },
    }
}

/// 显示器物理拓扑信息（跨平台统一模型）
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
#[allow(dead_code)]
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
    /// 最近一次同步导出的实时假桌面 PNG 路径（用于 OBS 图像源跨平台联动）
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
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum TrayEvent {
    ShowEditor,
    SetEnabled(bool),
    SetLocalViewMode(LocalViewMode),
    SwitchScene(String),
    QuitApp,
}

/// UI 发往后台引擎的指令
#[allow(dead_code)]
pub enum EngineCommand {
    ApplyConfig(AppConfig),
    Shutdown,
}

/// 解析 Linux `xrandr --query` 输出的多显示器拓扑（纯 Rust，跨平台可测）
#[allow(dead_code)]
pub fn parse_xrandr_monitors(output: &str) -> Vec<MonitorInfo> {
    let mut monitors = Vec::new();
    for line in output.lines() {
        if !line.contains(" connected") {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 3 {
            continue;
        }
        let name = tokens[0].to_string();
        let primary = tokens.contains(&"primary");
        let geom = tokens.iter().find_map(|&t| parse_xrandr_geometry(t));
        if let Some((w, h, x, y)) = geom {
            let idx = monitors.len() + 1;
            let display_label = if primary {
                format!("主显示器 {idx} ({w}×{h})")
            } else {
                format!("副显示器 {idx} ({w}×{h})")
            };
            // Linux 面板通常占底部或顶部 ~40px，给出保守工作区估计
            let work_h = (h - 40).max(240);
            monitors.push(MonitorInfo {
                device_name: name,
                display_label,
                primary,
                left: x,
                top: y,
                width: w.max(1),
                height: h.max(1),
                work_left: x,
                work_top: y,
                work_width: w.max(1),
                work_height: work_h,
            });
        }
    }
    monitors.sort_by_key(|m| (!m.primary, m.left, m.top));
    monitors
}

fn parse_xrandr_geometry(token: &str) -> Option<(i32, i32, i32, i32)> {
    // 格式如 2560x1440+0+0 或 1920x1080+2560+-100
    let x_pos = token.find('x')?;
    let rest_after_x = &token[x_pos + 1..];
    let plus1 = rest_after_x.find('+')?;
    let w: i32 = token[..x_pos].parse().ok()?;
    let h: i32 = rest_after_x[..plus1].parse().ok()?;
    let coords = &rest_after_x[plus1 + 1..];
    let plus2 = coords.find('+')?;
    let ox: i32 = coords[..plus2].parse().ok()?;
    let oy: i32 = coords[plus2 + 1..].parse().ok()?;
    if w > 0 && h > 0 {
        Some((w, h, ox, oy))
    } else {
        None
    }
}

/// 解析 Freedesktop `.desktop` 快捷方式中的本地化显示名称与图标名（优先 `Name[zh_CN]`）
pub fn parse_linux_desktop_entry(content: &str) -> (Option<String>, Option<String>) {
    let mut in_desktop_entry = false;
    let mut name_default: Option<String> = None;
    let mut name_zh_cn: Option<String> = None;
    let mut name_zh: Option<String> = None;
    let mut icon: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line.eq_ignore_ascii_case("[Desktop Entry]");
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if val.is_empty() {
            continue;
        }
        match key {
            "Name[zh_CN]" => name_zh_cn = Some(val.to_string()),
            "Name[zh]" | "Name[zh_Hans]" => name_zh = Some(val.to_string()),
            "Name" => name_default = Some(val.to_string()),
            "Icon" => icon = Some(val.to_string()),
            _ => {}
        }
    }

    (name_zh_cn.or(name_zh).or(name_default), icon)
}

/// 解析 macOS `.app/Contents/Info.plist` XML 中的显示名与图标文件名
pub fn parse_macos_info_plist(xml: &str) -> (Option<String>, Option<String>) {
    let display = extract_plist_string_value(xml, "CFBundleDisplayName")
        .or_else(|| extract_plist_string_value(xml, "CFBundleName"));
    let icon = extract_plist_string_value(xml, "CFBundleIconFile")
        .or_else(|| extract_plist_string_value(xml, "CFBundleIconName"));
    (display, icon)
}

fn extract_plist_string_value(xml: &str, key: &str) -> Option<String> {
    let needle = format!("<key>{key}</key>");
    let pos = xml.find(&needle)?;
    let after = &xml[pos + needle.len()..];
    let s_start = after.find("<string>")?;
    let val_start = s_start + "<string>".len();
    let s_end = after[val_start..].find("</string>")?;
    let val = after[val_start..val_start + s_end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

/// 按 Windows 真实版本号 (major, minor, build) 生成精准中文系统名称（供 RtlGetVersion 与跨平台单测使用）
#[allow(dead_code)]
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

/// 在系统文件管理器中打开指定目录（供「打开配置目录」使用）
#[allow(dead_code)]
pub fn open_directory_in_file_manager(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

#[cfg(test)]
mod cross_platform_tests {
    use super::*;

    #[test]
    fn test_capabilities_matrix_across_os_and_windows_builds() {
        let win11_24h2 = OsEnvironment {
            platform: PlatformKind::Windows,
            os_name: "Windows 11 24H2".into(),
            os_version: "10.0.26100".into(),
            windows_build: Some(26100),
            linux_session: None,
            desktop_env: "Windows Shell".into(),
        };
        let cap_24h2 = capabilities_for_env(&win11_24h2);
        assert!(cap_24h2.native_dual_view_stealth);
        assert!(cap_24h2.capture_excluded_console);
        assert!(cap_24h2.notes.iter().any(|n| n.contains("24H2")));

        let old_win10 = OsEnvironment {
            platform: PlatformKind::Windows,
            os_name: "Windows 10 1909".into(),
            os_version: "10.0.18363".into(),
            windows_build: Some(18363),
            linux_session: None,
            desktop_env: "Windows Shell".into(),
        };
        let cap_old = capabilities_for_env(&old_win10);
        assert!(!cap_old.native_dual_view_stealth);
        assert!(!cap_old.capture_excluded_console);
        assert!(cap_old.standalone_projection_window);
        assert!(cap_old.live_png_export_bridge);

        let mac = OsEnvironment {
            platform: PlatformKind::MacOs,
            os_name: "macOS 15.2".into(),
            os_version: "15.2".into(),
            windows_build: None,
            linux_session: None,
            desktop_env: "Aqua".into(),
        };
        let cap_mac = capabilities_for_env(&mac);
        assert!(cap_mac.capture_excluded_console);
        assert!(cap_mac.standalone_projection_window);

        let linux_wl = OsEnvironment {
            platform: PlatformKind::Linux,
            os_name: "Linux".into(),
            os_version: "6.8".into(),
            windows_build: None,
            linux_session: Some(LinuxSessionKind::Wayland),
            desktop_env: "GNOME".into(),
        };
        let cap_wl = capabilities_for_env(&linux_wl);
        assert!(!cap_wl.native_dual_view_stealth);
        assert!(cap_wl.live_png_export_bridge);
        assert!(cap_wl.notes.iter().any(|n| n.contains("Wayland")));
    }

    #[test]
    fn test_parse_xrandr_monitors_multi_display() {
        let sample = r#"
Screen 0: minimum 320 x 200, current 4480 x 1440, maximum 16384 x 16384
HDMI-1 connected 1920x1080+2560+180 (normal left inverted right x axis y axis) 527mm x 296mm
   1920x1080     60.00*+
DP-1 connected primary 2560x1440+0+0 (normal left inverted right x axis y axis) 597mm x 336mm
   2560x1440    144.00*+
DP-2 disconnected (normal left inverted right x axis y axis)
"#;
        let mons = parse_xrandr_monitors(sample);
        assert_eq!(mons.len(), 2);
        // 主显示器必须排第一
        assert!(mons[0].primary);
        assert_eq!(mons[0].device_name, "DP-1");
        assert_eq!((mons[0].width, mons[0].height, mons[0].left, mons[0].top), (2560, 1440, 0, 0));
        assert!(!mons[1].primary);
        assert_eq!(mons[1].device_name, "HDMI-1");
        assert_eq!(
            (mons[1].width, mons[1].height, mons[1].left, mons[1].top),
            (1920, 1080, 2560, 180)
        );
    }

    #[test]
    fn test_parse_linux_desktop_entry_zh_cn_priority() {
        let sample = r#"
[Desktop Entry]
Type=Application
Name=Visual Studio Code
Name[zh_CN]=VS Code 代码编辑器
Icon=visual-studio-code
Exec=/usr/bin/code %F

[Desktop Action new-empty-window]
Name=New Empty Window
"#;
        let (name, icon) = parse_linux_desktop_entry(sample);
        assert_eq!(name.as_deref(), Some("VS Code 代码编辑器"));
        assert_eq!(icon.as_deref(), Some("visual-studio-code"));
    }

    #[test]
    fn test_parse_macos_info_plist() {
        let plist = r#"
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>WeChat</string>
    <key>CFBundleDisplayName</key>
    <string>微信</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon.icns</string>
</dict>
</plist>
"#;
        let (name, icon) = parse_macos_info_plist(plist);
        assert_eq!(name.as_deref(), Some("微信"));
        assert_eq!(icon.as_deref(), Some("AppIcon.icns"));
    }

    #[test]
    fn test_classify_windows_version_generations() {
        assert!(classify_windows_version(10, 0, 26100).0.contains("Windows 11 24H2+"));
        assert!(classify_windows_version(10, 0, 22631).0.contains("Windows 11 23H2"));
        assert!(classify_windows_version(10, 0, 22000).0.contains("Windows 11 21H2"));
        assert!(classify_windows_version(10, 0, 19045).0.contains("Windows 10 22H2"));
        assert!(classify_windows_version(10, 0, 18363).0.contains("1903/1909"));
        assert!(classify_windows_version(6, 3, 9600).0.contains("Windows 6.3"));
    }
}
