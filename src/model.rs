use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 本机肉眼看到的视觉模式（不影响录屏软件，录屏软件始终只看假桌面）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalViewMode {
    /// 完整真实桌面：本机肉眼 100% 看到自己的原壁纸与原图标，与平时无异
    FullRealDesktop,
    /// 透视叠加模式：本机肉眼看到“假桌面底图/摆件 + 悬浮真实图标”，方便对照假桌面布局同时照常点击真图标
    RealIconsOverFake,
}

impl Default for LocalViewMode {
    fn default() -> Self {
        Self::FullRealDesktop
    }
}

/// 壁纸填充方式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallpaperFit {
    Cover,
    Contain,
    Stretch,
}

impl Default for WallpaperFit {
    fn default() -> Self {
        Self::Cover
    }
}

/// 假桌面背景配置
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum BackgroundConfig {
    Solid {
        color: [u8; 3],
    },
    Gradient {
        top_left: [u8; 3],
        bottom_right: [u8; 3],
        #[serde(default)]
        subtle_grid: bool,
    },
    Image {
        path: String,
        #[serde(default)]
        fit: WallpaperFit,
        /// 暗度调节 0.0 (原图) ~ 0.75 (较暗)
        #[serde(default)]
        darken: f32,
        /// 轻微高斯模糊半径 (0..12)
        #[serde(default)]
        blur: f32,
    },
}

impl Default for BackgroundConfig {
    fn default() -> Self {
        Self::Gradient {
            top_left: [17, 25, 42],
            bottom_right: [10, 14, 24],
            subtle_grid: true,
        }
    }
}

/// 内置矢量桌面图标类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuiltinIcon {
    ThisPc,
    RecycleBin,
    Folder,
    Document,
    Code,
    Browser,
    Notes,
    Media,
}

impl BuiltinIcon {
    pub const ALL: &'static [BuiltinIcon] = &[
        BuiltinIcon::ThisPc,
        BuiltinIcon::RecycleBin,
        BuiltinIcon::Folder,
        BuiltinIcon::Document,
        BuiltinIcon::Code,
        BuiltinIcon::Browser,
        BuiltinIcon::Notes,
        BuiltinIcon::Media,
    ];

    pub fn label_zh(self) -> &'static str {
        match self {
            BuiltinIcon::ThisPc => "此电脑",
            BuiltinIcon::RecycleBin => "回收站",
            BuiltinIcon::Folder => "文件夹",
            BuiltinIcon::Document => "文档",
            BuiltinIcon::Code => "代码项目",
            BuiltinIcon::Browser => "浏览器",
            BuiltinIcon::Notes => "笔记",
            BuiltinIcon::Media => "媒体视频",
        }
    }
}

/// 假桌面图标的图像来源
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source")]
pub enum IconSource {
    Builtin {
        icon: BuiltinIcon,
    },
    /// 自定义图片或从本地 .exe / .lnk / .ico / 文件夹 提取的图标
    FilePath {
        path: String,
    },
}

/// 摆放在假桌面上的具体元素类型
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ItemKind {
    /// 仿 Windows 真实桌面图标（图标 + 底部居中带投影标签）
    FakeIcon {
        label: String,
        icon: IconSource,
        #[serde(default = "default_white")]
        text_color: [u8; 3],
    },
    /// 自由图片 / Logo / 透明 PNG 贴纸
    ImageSticker {
        path: String,
        #[serde(default = "default_corner_radius")]
        corner_radius: f32,
        #[serde(default = "default_true")]
        shadow: bool,
    },
    /// 文本水印 / 便签信息卡
    TextCard {
        title: String,
        body: String,
        #[serde(default = "default_white")]
        text_color: [u8; 3],
        #[serde(default = "default_card_bg")]
        bg_color: [u8; 4],
        #[serde(default = "default_font_size")]
        font_size: f32,
        #[serde(default = "default_card_radius")]
        corner_radius: f32,
        #[serde(default = "default_true")]
        show_background: bool,
    },
    /// 实时时钟与日期小组件
    ClockWidget {
        #[serde(default = "default_white")]
        text_color: [u8; 3],
        #[serde(default = "default_clock_bg")]
        bg_color: [u8; 4],
        #[serde(default = "default_true")]
        show_seconds: bool,
        #[serde(default = "default_true")]
        show_date: bool,
        #[serde(default = "default_true")]
        show_background: bool,
    },
    /// 桌面整理分区底板（可把假图标摆在分区内）
    ZonePanel {
        title: String,
        #[serde(default = "default_zone_bg")]
        bg_color: [u8; 4],
        #[serde(default = "default_zone_border")]
        border_color: [u8; 4],
        #[serde(default = "default_white")]
        title_color: [u8; 3],
        #[serde(default = "default_card_radius")]
        corner_radius: f32,
    },
}

fn default_white() -> [u8; 3] {
    [244, 247, 252]
}
fn default_card_bg() -> [u8; 4] {
    [18, 22, 33, 210]
}
fn default_clock_bg() -> [u8; 4] {
    [16, 20, 30, 175]
}
fn default_zone_bg() -> [u8; 4] {
    [15, 19, 29, 130]
}
fn default_zone_border() -> [u8; 4] {
    [148, 163, 184, 70]
}
fn default_corner_radius() -> f32 {
    8.0
}
fn default_card_radius() -> f32 {
    14.0
}
fn default_font_size() -> f32 {
    18.0
}
fn default_true() -> bool {
    true
}
fn default_opacity() -> f32 {
    1.0
}

/// 假桌面摆放元素（坐标为归一化比例 0.0..1.0，自动适配任意分辨率）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesktopItem {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    pub kind: ItemKind,
}

impl DesktopItem {
    pub fn display_name(&self) -> String {
        match &self.kind {
            ItemKind::FakeIcon { label, .. } => {
                if label.trim().is_empty() {
                    "假图标".into()
                } else {
                    format!("图标 · {}", label.trim())
                }
            }
            ItemKind::ImageSticker { path, .. } => {
                let fname = std::path::Path::new(path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("未选图片");
                format!("贴图 · {fname}")
            }
            ItemKind::TextCard { title, body, .. } => {
                let s = if !title.trim().is_empty() {
                    title.trim()
                } else if !body.trim().is_empty() {
                    body.trim()
                } else {
                    "空白文字卡"
                };
                let short: String = s.chars().take(12).collect();
                format!("文字 · {short}")
            }
            ItemKind::ClockWidget { .. } => "小组件 · 实时时钟".into(),
            ItemKind::ZonePanel { title, .. } => {
                if title.trim().is_empty() {
                    "分区底板".into()
                } else {
                    format!("分区 · {}", title.trim())
                }
            }
        }
    }
}

/// 一套完整的假桌面场景预设
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenePreset {
    pub id: String,
    pub name: String,
    pub background: BackgroundConfig,
    pub items: Vec<DesktopItem>,
}

/// 全局应用配置（JSON 持久化）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub local_view_mode: LocalViewMode,
    /// 控制台主窗口是否对 OBS/录屏隐身（默认开启，录屏时调整假桌面也不会穿帮）
    #[serde(default = "default_true")]
    pub exclude_editor_from_capture: bool,
    /// 画布拖拽时是否开启网格对齐
    #[serde(default = "default_true")]
    pub snap_to_grid: bool,
    /// 目标生效显示器名称列表；为空表示全部显示器均启用
    #[serde(default)]
    pub enabled_monitors: Vec<String>,
    pub active_scene_id: String,
    pub next_item_id: u64,
    pub scenes: Vec<ScenePreset>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let scenes = default_presets();
        let active_scene_id = scenes[0].id.clone();
        Self {
            enabled: true,
            local_view_mode: LocalViewMode::FullRealDesktop,
            exclude_editor_from_capture: true,
            snap_to_grid: true,
            enabled_monitors: Vec::new(),
            active_scene_id,
            next_item_id: 100,
            scenes,
        }
    }
}

impl AppConfig {
    pub fn active_scene(&self) -> &ScenePreset {
        self.scenes
            .iter()
            .find(|s| s.id == self.active_scene_id)
            .unwrap_or(&self.scenes[0])
    }

    pub fn active_scene_mut(&mut self) -> &mut ScenePreset {
        let idx = self
            .scenes
            .iter()
            .position(|s| s.id == self.active_scene_id)
            .unwrap_or(0);
        &mut self.scenes[idx]
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_item_id;
        self.next_item_id = self.next_item_id.saturating_add(1);
        id
    }

    /// 配置文件路径：优先与 EXE 同目录（方便绿色便携），若目录只读则回退至 %APPDATA%\DeskCloak\
    pub fn config_path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable = dir.join("deskcloak_config.json");
                if portable.exists() {
                    return portable;
                }
                // 检测 EXE 所在目录是否可写
                let probe = dir.join(".deskcloak_write_test");
                if std::fs::write(&probe, b"").is_ok() {
                    let _ = std::fs::remove_file(&probe);
                    return portable;
                }
            }
        }
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("DeskCloak").join("deskcloak_config.json")
    }

    pub fn load_or_default() -> Self {
        let path = Self::config_path();
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text) {
                if cfg.scenes.is_empty() {
                    cfg.scenes = default_presets();
                }
                if !cfg.scenes.iter().any(|s| s.id == cfg.active_scene_id) {
                    cfg.active_scene_id = cfg.scenes[0].id.clone();
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }
}

pub fn default_presets() -> Vec<ScenePreset> {
    vec![
        ScenePreset {
            id: "clean_desk".into(),
            name: "极简清净桌面".into(),
            background: BackgroundConfig::Gradient {
                top_left: [18, 32, 54],
                bottom_right: [10, 15, 28],
                subtle_grid: false,
            },
            items: vec![
                DesktopItem {
                    id: 1,
                    x: 0.014,
                    y: 0.022,
                    w: 0.048,
                    h: 0.095,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::FakeIcon {
                        label: "此电脑".into(),
                        icon: IconSource::Builtin {
                            icon: BuiltinIcon::ThisPc,
                        },
                        text_color: [244, 247, 252],
                    },
                },
                DesktopItem {
                    id: 2,
                    x: 0.014,
                    y: 0.132,
                    w: 0.048,
                    h: 0.095,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::FakeIcon {
                        label: "回收站".into(),
                        icon: IconSource::Builtin {
                            icon: BuiltinIcon::RecycleBin,
                        },
                        text_color: [244, 247, 252],
                    },
                },
                DesktopItem {
                    id: 3,
                    x: 0.014,
                    y: 0.242,
                    w: 0.048,
                    h: 0.095,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::FakeIcon {
                        label: "演示素材".into(),
                        icon: IconSource::Builtin {
                            icon: BuiltinIcon::Folder,
                        },
                        text_color: [244, 247, 252],
                    },
                },
                DesktopItem {
                    id: 4,
                    x: 0.805,
                    y: 0.04,
                    w: 0.165,
                    h: 0.125,
                    opacity: 0.96,
                    visible: true,
                    locked: false,
                    kind: ItemKind::ClockWidget {
                        text_color: [244, 247, 252],
                        bg_color: [15, 23, 42, 165],
                        show_seconds: false,
                        show_date: true,
                        show_background: true,
                    },
                },
            ],
        },
        ScenePreset {
            id: "studio_zones".into(),
            name: "录屏分区工作台".into(),
            background: BackgroundConfig::Gradient {
                top_left: [19, 24, 34],
                bottom_right: [11, 13, 19],
                subtle_grid: true,
            },
            items: vec![
                DesktopItem {
                    id: 10,
                    x: 0.024,
                    y: 0.042,
                    w: 0.22,
                    h: 0.42,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::ZonePanel {
                        title: "常用工具".into(),
                        bg_color: [16, 21, 32, 160],
                        border_color: [100, 116, 139, 75],
                        title_color: [203, 213, 225],
                        corner_radius: 14.0,
                    },
                },
                DesktopItem {
                    id: 11,
                    x: 0.04,
                    y: 0.115,
                    w: 0.048,
                    h: 0.095,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::FakeIcon {
                        label: "项目源码".into(),
                        icon: IconSource::Builtin {
                            icon: BuiltinIcon::Code,
                        },
                        text_color: [241, 245, 249],
                    },
                },
                DesktopItem {
                    id: 12,
                    x: 0.105,
                    y: 0.115,
                    w: 0.048,
                    h: 0.095,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::FakeIcon {
                        label: "技术文档".into(),
                        icon: IconSource::Builtin {
                            icon: BuiltinIcon::Document,
                        },
                        text_color: [241, 245, 249],
                    },
                },
                DesktopItem {
                    id: 13,
                    x: 0.17,
                    y: 0.115,
                    w: 0.048,
                    h: 0.095,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::FakeIcon {
                        label: "浏览器".into(),
                        icon: IconSource::Builtin {
                            icon: BuiltinIcon::Browser,
                        },
                        text_color: [241, 245, 249],
                    },
                },
                DesktopItem {
                    id: 14,
                    x: 0.72,
                    y: 0.76,
                    w: 0.25,
                    h: 0.145,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::TextCard {
                        title: "录制演示环境".into(),
                        body: "双击任意文字卡即可在控制台修改标题与说明，支持自由拖拽摆放。".into(),
                        text_color: [236, 241, 249],
                        bg_color: [18, 24, 38, 210],
                        font_size: 16.0,
                        corner_radius: 14.0,
                        show_background: true,
                    },
                },
                DesktopItem {
                    id: 15,
                    x: 0.805,
                    y: 0.042,
                    w: 0.165,
                    h: 0.125,
                    opacity: 1.0,
                    visible: true,
                    locked: false,
                    kind: ItemKind::ClockWidget {
                        text_color: [241, 245, 249],
                        bg_color: [16, 21, 32, 175],
                        show_seconds: true,
                        show_date: true,
                        show_background: true,
                    },
                },
            ],
        },
        ScenePreset {
            id: "pure_minimal".into(),
            name: "纯粹无图标壁纸".into(),
            background: BackgroundConfig::Gradient {
                top_left: [24, 36, 52],
                bottom_right: [14, 18, 28],
                subtle_grid: false,
            },
            items: Vec::new(),
        },
    ]
}
