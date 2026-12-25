use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// 控制台界面主题（默认明亮浅色，支持顶栏一键切换）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiTheme {
    #[default]
    Light,
    Dark,
}

/// 本机肉眼看到的视觉模式（不影响录屏软件，录屏软件始终只看假桌面）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LocalViewMode {
    /// 完整真实桌面：本机肉眼 100% 看到自己的原壁纸与原图标，与平时无异
    #[default]
    FullRealDesktop,
    /// 透视叠加模式：本机肉眼看到“假桌面底图/摆件 + 悬浮真实图标”，方便对照假桌面布局同时照常点击真图标
    RealIconsOverFake,
}

/// 壁纸填充方式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WallpaperFit {
    #[default]
    Cover,
    Contain,
    Stretch,
}

/// 背景类型标识
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundKind {
    Solid,
    Gradient,
    Image,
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

impl BackgroundConfig {
    pub fn kind(&self) -> BackgroundKind {
        match self {
            Self::Solid { .. } => BackgroundKind::Solid,
            Self::Gradient { .. } => BackgroundKind::Gradient,
            Self::Image { .. } => BackgroundKind::Image,
        }
    }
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

/// 独立记忆每种背景模式的参数，切换“质感渐变 / 本地图片 / 纯色”时永不清空上次设置
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundMemory {
    #[serde(default = "default_solid_bg_color")]
    pub solid_color: [u8; 3],
    #[serde(default = "default_grad_tl")]
    pub grad_top_left: [u8; 3],
    #[serde(default = "default_grad_br")]
    pub grad_bottom_right: [u8; 3],
    #[serde(default)]
    pub grad_subtle_grid: bool,
    #[serde(default)]
    pub image_path: String,
    #[serde(default)]
    pub image_fit: WallpaperFit,
    #[serde(default)]
    pub image_darken: f32,
    #[serde(default)]
    pub image_blur: f32,
}

fn default_solid_bg_color() -> [u8; 3] {
    [18, 22, 30]
}
fn default_grad_tl() -> [u8; 3] {
    [18, 32, 54]
}
fn default_grad_br() -> [u8; 3] {
    [10, 15, 28]
}

impl Default for BackgroundMemory {
    fn default() -> Self {
        Self {
            solid_color: default_solid_bg_color(),
            grad_top_left: default_grad_tl(),
            grad_bottom_right: default_grad_br(),
            grad_subtle_grid: false,
            image_path: String::new(),
            image_fit: WallpaperFit::Cover,
            image_darken: 0.0,
            image_blur: 0.0,
        }
    }
}

impl BackgroundMemory {
    pub fn record_from(&mut self, bg: &BackgroundConfig) {
        match bg {
            BackgroundConfig::Solid { color } => {
                self.solid_color = *color;
            }
            BackgroundConfig::Gradient {
                top_left,
                bottom_right,
                subtle_grid,
            } => {
                self.grad_top_left = *top_left;
                self.grad_bottom_right = *bottom_right;
                self.grad_subtle_grid = *subtle_grid;
            }
            BackgroundConfig::Image {
                path,
                fit,
                darken,
                blur,
            } => {
                self.image_path = path.clone();
                self.image_fit = *fit;
                self.image_darken = *darken;
                self.image_blur = *blur;
            }
        }
    }

    pub fn build_kind(&self, kind: BackgroundKind) -> BackgroundConfig {
        match kind {
            BackgroundKind::Solid => BackgroundConfig::Solid {
                color: self.solid_color,
            },
            BackgroundKind::Gradient => BackgroundConfig::Gradient {
                top_left: self.grad_top_left,
                bottom_right: self.grad_bottom_right,
                subtle_grid: self.grad_subtle_grid,
            },
            BackgroundKind::Image => BackgroundConfig::Image {
                path: self.image_path.clone(),
                fit: self.image_fit,
                darken: self.image_darken,
                blur: self.image_blur,
            },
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
    24.0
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

/// Windows 原生桌面图标网格（默认按本机 SysListView32 实测间距，从左上角按列纵向排列）
#[derive(Debug, Clone, Copy)]
pub struct DesktopIconGrid {
    pub origin_x: f32,
    pub origin_y: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub cols: usize,
    pub rows: usize,
}

impl DesktopIconGrid {
    #[allow(clippy::too_many_arguments)]
    pub fn from_monitor(
        mon_w: i32,
        mon_h: i32,
        work_left: i32,
        work_top: i32,
        work_w: i32,
        work_h: i32,
        mon_left: i32,
        mon_top: i32,
        grid_px: (i32, i32),
    ) -> Self {
        let mw = mon_w.max(640) as f32;
        let mh = mon_h.max(480) as f32;
        let gx = grid_px.0.clamp(56, 180) as f32;
        let gy = grid_px.1.clamp(72, 200) as f32;

        let pad_x = ((work_left - mon_left).max(0) as f32 + 4.0) / mw;
        let pad_y = ((work_top - mon_top).max(0) as f32 + 4.0) / mh;
        let usable_w = (work_w.max(320) as f32 - 8.0).max(gx);
        let usable_h = (work_h.max(240) as f32 - 8.0).max(gy);

        let cols = (usable_w / gx).floor().max(1.0) as usize;
        let rows = (usable_h / gy).floor().max(1.0) as usize;

        Self {
            origin_x: pad_x,
            origin_y: pad_y,
            cell_w: gx / mw,
            cell_h: gy / mh,
            cols,
            rows,
        }
    }

    pub fn slot_to_norm(&self, col: usize, row: usize) -> (f32, f32) {
        let c = col.min(self.cols.saturating_sub(1));
        let r = row.min(self.rows.saturating_sub(1));
        (
            self.origin_x + c as f32 * self.cell_w,
            self.origin_y + r as f32 * self.cell_h,
        )
    }

    /// 将任意归一化左上角坐标吸附到最近的原生桌面单元格 (col, row)
    pub fn norm_to_slot(&self, x: f32, y: f32) -> (usize, usize) {
        let c = ((x - self.origin_x) / self.cell_w)
            .round()
            .clamp(0.0, self.cols.saturating_sub(1) as f32) as usize;
        let r = ((y - self.origin_y) / self.cell_h)
            .round()
            .clamp(0.0, self.rows.saturating_sub(1) as f32) as usize;
        (c, r)
    }

    /// 统计当前方案中已被其他假图标占据的格位集合
    pub fn occupied_slots(&self, items: &[DesktopItem], exclude_id: Option<u64>) -> Vec<(usize, usize)> {
        items
            .iter()
            .filter(|it| {
                Some(it.id) != exclude_id && matches!(it.kind, ItemKind::FakeIcon { .. })
            })
            .map(|it| self.norm_to_slot(it.x, it.y))
            .collect()
    }

    /// 按 Windows 原生桌面顺序（从第 0 列第 0 行往下排，满一列自动换右侧下一列）寻找首个空闲格位
    pub fn first_free_slot(&self, items: &[DesktopItem]) -> (usize, usize) {
        let occ = self.occupied_slots(items, None);
        for col in 0..self.cols {
            for row in 0..self.rows {
                if !occ.contains(&(col, row)) {
                    return (col, row);
                }
            }
        }
        (0, 0)
    }

    /// 寻找距离指定目标格位最近的空闲格位（避免拖拽/拖放重叠）
    pub fn nearest_free_slot(
        &self,
        items: &[DesktopItem],
        target: (usize, usize),
        exclude_id: Option<u64>,
    ) -> (usize, usize) {
        let occ = self.occupied_slots(items, exclude_id);
        if !occ.contains(&target) {
            return target;
        }
        let mut best = target;
        let mut best_dist = usize::MAX;
        for col in 0..self.cols {
            for row in 0..self.rows {
                if occ.contains(&(col, row)) {
                    continue;
                }
                let dc = col.abs_diff(target.0);
                let dr = row.abs_diff(target.1);
                let d = dc * dc + dr * dr;
                if d < best_dist {
                    best_dist = d;
                    best = (col, row);
                }
            }
        }
        best
    }

    /// 一键按 Windows 原生纵向列序整齐排列当前方案内的所有假桌面图标
    pub fn auto_arrange_icons(&self, items: &mut [DesktopItem]) {
        let mut col = 0usize;
        let mut row = 0usize;
        for it in items.iter_mut() {
            if !matches!(it.kind, ItemKind::FakeIcon { .. }) || it.locked {
                continue;
            }
            let (nx, ny) = self.slot_to_norm(col, row);
            it.x = nx;
            it.y = ny;
            it.w = self.cell_w;
            it.h = self.cell_h;
            row += 1;
            if row >= self.rows {
                row = 0;
                col = (col + 1).min(self.cols.saturating_sub(1));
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
    /// 各背景模式独立记忆，切换标签时保留之前的图片/颜色/参数
    #[serde(default)]
    pub bg_memory: BackgroundMemory,
    pub items: Vec<DesktopItem>,
}

impl ScenePreset {
    /// 将当前激活的背景参数同步进记忆槽
    pub fn sync_background_memory(&mut self) {
        self.bg_memory.record_from(&self.background);
    }

    /// 切换背景类型（先保存当前类型参数，再恢复目标类型记忆的参数）
    pub fn switch_background_kind(&mut self, target: BackgroundKind) {
        if self.background.kind() == target {
            return;
        }
        self.bg_memory.record_from(&self.background);
        self.background = self.bg_memory.build_kind(target);
    }

    /// 导出为带版本头的独立方案 JSON（`.dcscene.json`），便于跨设备分享与备份
    pub fn export_json(&self) -> Result<String, serde_json::Error> {
        let mut clean = self.clone();
        clean.sync_background_memory();
        let bundle = SceneExchangeBundle {
            format: "deskcloak-scene".into(),
            schema_version: 1,
            scene: clean,
        };
        serde_json::to_string_pretty(&bundle)
    }

    /// 从 `.dcscene.json`（或裸 ScenePreset JSON）安全导入，自动去重方案 ID 与全部摆件 ID
    pub fn import_json(
        text: &str,
        alloc_id: &mut impl FnMut() -> u64,
        existing_scene_ids: &[String],
    ) -> Result<Self, String> {
        let mut sc = if let Ok(bundle) = serde_json::from_str::<SceneExchangeBundle>(text) {
            bundle.scene
        } else {
            serde_json::from_str::<ScenePreset>(text)
                .map_err(|e| format!("方案文件格式无效：{e}"))?
        };

        if sc.name.trim().is_empty() {
            sc.name = "导入方案".into();
        }
        if sc.id.trim().is_empty() || existing_scene_ids.iter().any(|eid| eid == &sc.id) {
            let base = if sc.id.trim().is_empty() {
                "imported_scene"
            } else {
                sc.id.trim()
            };
            let mut n = 1usize;
            let mut cand = format!("{base}_import_{n}");
            while existing_scene_ids.iter().any(|eid| eid == &cand) {
                n += 1;
                cand = format!("{base}_import_{n}");
            }
            sc.id = cand;
        }
        for item in &mut sc.items {
            item.id = alloc_id();
        }
        sc.sync_background_memory();
        Ok(sc)
    }
}

/// 跨设备方案预设导入/导出封装格式（`.dcscene.json`）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneExchangeBundle {
    pub format: String,
    pub schema_version: u32,
    pub scene: ScenePreset,
}

/// 画布与属性编辑撤销/重做历史栈（保留最近 N 次状态快照，去重相邻无变更状态）
#[derive(Debug, Clone)]
pub struct SceneHistory {
    undo: Vec<ScenePreset>,
    redo: Vec<ScenePreset>,
    limit: usize,
}

impl SceneHistory {
    pub fn new(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// 在即将修改当前场景前压入旧快照
    pub fn record(&mut self, before: ScenePreset) {
        if self.undo.last() == Some(&before) {
            return;
        }
        self.undo.push(before);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, current: ScenePreset) -> Option<ScenePreset> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        if self.redo.len() > self.limit {
            self.redo.remove(0);
        }
        Some(prev)
    }

    pub fn redo(&mut self, current: ScenePreset) -> Option<ScenePreset> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        Some(next)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// 全局应用配置（JSON 持久化）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub ui_theme: UiTheme,
    #[serde(default)]
    pub local_view_mode: LocalViewMode,
    /// 控制台主窗口是否对 OBS/录屏隐身（默认开启，录屏时调整假桌面也不会穿帮）
    #[serde(default = "default_true")]
    pub exclude_editor_from_capture: bool,
    /// 画布拖拽时是否开启网格对齐
    #[serde(default = "default_true")]
    pub snap_to_grid: bool,
    /// 是否启用全局快捷键（Ctrl+Alt+Shift+D 开关隐身，Ctrl+Alt+Shift+N 轮切方案）
    #[serde(default = "default_true")]
    pub global_hotkeys_enabled: bool,
    /// 是否同步将假桌面渲染导出为 live_fake_desktop.png（供 OBS 图像源跨平台联动）
    #[serde(default = "default_sync_live_png")]
    pub sync_live_png: bool,
    /// 被用户关闭护航的显示器设备名黑名单（为空表示全部显示器启用，关闭全部屏幕也不会反向全开）
    #[serde(default)]
    pub disabled_monitors: Vec<String>,
    pub active_scene_id: String,
    pub next_item_id: u64,
    pub scenes: Vec<ScenePreset>,
}

fn default_sync_live_png() -> bool {
    !cfg!(target_os = "windows")
}

impl Default for AppConfig {
    fn default() -> Self {
        let scenes = default_presets();
        let active_scene_id = scenes[0].id.clone();
        Self {
            enabled: true,
            ui_theme: UiTheme::Light,
            local_view_mode: LocalViewMode::FullRealDesktop,
            exclude_editor_from_capture: true,
            snap_to_grid: true,
            global_hotkeys_enabled: true,
            sync_live_png: default_sync_live_png(),
            disabled_monitors: Vec::new(),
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

    pub fn switch_scene(&mut self, scene_id: &str) -> bool {
        if self.active_scene_id == scene_id {
            return false;
        }
        if self.scenes.iter().any(|s| s.id == scene_id) {
            self.active_scene_id = scene_id.to_string();
            true
        } else {
            false
        }
    }

    /// 轮切至下一套方案并返回新的方案 ID（用于全局快捷键盲操）
    #[allow(dead_code)]
    pub fn cycle_next_scene(&mut self) -> Option<String> {
        if self.scenes.len() <= 1 {
            return None;
        }
        let cur_idx = self
            .scenes
            .iter()
            .position(|s| s.id == self.active_scene_id)
            .unwrap_or(0);
        let next_idx = (cur_idx + 1) % self.scenes.len();
        let next_id = self.scenes[next_idx].id.clone();
        self.active_scene_id = next_id.clone();
        Some(next_id)
    }

    pub fn is_monitor_enabled(&self, device_name: &str) -> bool {
        !self.disabled_monitors.iter().any(|d| d == device_name)
    }

    pub fn set_monitor_enabled(&mut self, device_name: &str, enabled: bool) {
        if enabled {
            self.disabled_monitors.retain(|d| d != device_name);
        } else if !self.disabled_monitors.iter().any(|d| d == device_name) {
            self.disabled_monitors.push(device_name.to_string());
        }
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_item_id;
        self.next_item_id = self.next_item_id.saturating_add(1);
        id
    }

    /// 持久化数据目录：统一置于系统临时目录 `%TEMP%\DeskCloak\`，保持 EXE 所在目录零残留
    pub fn config_dir() -> PathBuf {
        std::env::temp_dir().join("DeskCloak")
    }

    /// 配置文件路径：统一存于系统临时目录 `%TEMP%\DeskCloak\deskcloak_config.json`
    pub fn config_path() -> PathBuf {
        Self::config_dir().join("deskcloak_config.json")
    }

    /// 旧版本遗留配置候选路径（EXE 同目录 / %APPDATA%\DeskCloak），用于首次升级无感迁移
    pub fn legacy_config_paths() -> Vec<PathBuf> {
        let target = Self::config_path();
        let mut paths = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable = dir.join("deskcloak_config.json");
                if portable != target {
                    paths.push(portable);
                }
            }
        }
        if let Some(base) = dirs::config_dir() {
            let roaming = base.join("DeskCloak").join("deskcloak_config.json");
            if roaming != target && !paths.contains(&roaming) {
                paths.push(roaming);
            }
        }
        paths
    }

    pub fn load_from_path(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut cfg = serde_json::from_str::<AppConfig>(&text).ok()?;
        if cfg.scenes.is_empty() {
            cfg.scenes = default_presets();
        }
        for sc in &mut cfg.scenes {
            sc.sync_background_memory();
        }
        if !cfg.scenes.iter().any(|s| s.id == cfg.active_scene_id) {
            cfg.active_scene_id = cfg.scenes[0].id.clone();
        }
        Some(cfg)
    }

    /// 加载配置：优先读取目标路径；若不存在则自动从旧版本路径迁移并持久化到目标路径
    pub fn load_with_migration(target: &Path, legacy_paths: &[PathBuf]) -> Self {
        if let Some(cfg) = Self::load_from_path(target) {
            return cfg;
        }
        for legacy in legacy_paths {
            if let Some(cfg) = Self::load_from_path(legacy) {
                let _ = cfg.save_to_path(target);
                return cfg;
            }
        }
        Self::default()
    }

    pub fn load_or_default() -> Self {
        let path = Self::config_path();
        let legacy = Self::legacy_config_paths();
        Self::load_with_migration(&path, &legacy)
    }

    /// 原子落盘写入（进程内互斥 + 写临时文件再覆盖，避免 UI 与托盘线程并发保存互相踩踏）
    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        static SAVE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        let _guard = SAVE_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, &json)?;
        if std::fs::rename(&tmp, path).is_err() {
            // Windows 目标文件存在时 rename 可能返回 AlreadyExists，回退直接覆盖并清临时文件
            std::fs::write(path, &json)?;
            let _ = std::fs::remove_file(&tmp);
        }
        Ok(())
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::config_path();
        self.save_to_path(&path)
    }
}

pub fn default_presets() -> Vec<ScenePreset> {
    let mut presets = vec![
        ScenePreset {
            id: "clean_desk".into(),
            name: "极简清净桌面".into(),
            background: BackgroundConfig::Gradient {
                top_left: [18, 32, 54],
                bottom_right: [10, 15, 28],
                subtle_grid: false,
            },
            bg_memory: BackgroundMemory::default(),
            items: vec![
                DesktopItem {
                    id: 1,
                    x: 4.0 / 1920.0,
                    y: 4.0 / 1080.0,
                    w: 76.0 / 1920.0,
                    h: 100.0 / 1080.0,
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
                    x: 4.0 / 1920.0,
                    y: 104.0 / 1080.0,
                    w: 76.0 / 1920.0,
                    h: 100.0 / 1080.0,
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
                    x: 4.0 / 1920.0,
                    y: 204.0 / 1080.0,
                    w: 76.0 / 1920.0,
                    h: 100.0 / 1080.0,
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
            bg_memory: BackgroundMemory::default(),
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
                        body: "双击画布中的文字卡即可在右侧编辑内容，支持自由拖拽摆放。".into(),
                        text_color: [236, 241, 249],
                        bg_color: [18, 24, 38, 210],
                        font_size: 22.0,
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
            bg_memory: BackgroundMemory::default(),
            items: Vec::new(),
        },
    ];
    for p in &mut presets {
        p.sync_background_memory();
    }
    presets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scene_switching_and_persistence() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.active_scene_id, "clean_desk");
        assert!(cfg.switch_scene("studio_zones"));
        assert_eq!(cfg.active_scene().name, "录屏分区工作台");
        assert!(!cfg.switch_scene("non_existent"));
        assert_eq!(cfg.active_scene_id, "studio_zones");

        let tmp = std::env::temp_dir().join("deskcloak_unit_test_cfg.json");
        let _ = std::fs::remove_file(&tmp);
        cfg.save_to_path(&tmp).expect("save config");
        let reloaded = AppConfig::load_from_path(&tmp).expect("load config");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(reloaded.active_scene_id, "studio_zones");
        assert_eq!(reloaded.ui_theme, UiTheme::Light);
    }

    #[test]
    fn test_background_memory_preserves_all_modes() {
        let mut cfg = AppConfig::default();
        let sc = cfg.active_scene_mut();

        // 1. 切到本地图片并配置自定义路径与参数
        sc.switch_background_kind(BackgroundKind::Image);
        sc.background = BackgroundConfig::Image {
            path: r"C:\wallpapers\clean.png".into(),
            fit: WallpaperFit::Contain,
            darken: 0.35,
            blur: 4.5,
        };
        sc.sync_background_memory();

        // 2. 切到纯色并修改自定义颜色
        sc.switch_background_kind(BackgroundKind::Solid);
        sc.background = BackgroundConfig::Solid { color: [12, 34, 56] };
        sc.sync_background_memory();

        // 3. 切到渐变并开启网格
        sc.switch_background_kind(BackgroundKind::Gradient);
        sc.background = BackgroundConfig::Gradient {
            top_left: [1, 2, 3],
            bottom_right: [4, 5, 6],
            subtle_grid: true,
        };
        sc.sync_background_memory();

        // 4. 切回本地图片 -> 原路径/填充/压暗/虚化必须原封不动保留！
        sc.switch_background_kind(BackgroundKind::Image);
        assert_eq!(
            sc.background,
            BackgroundConfig::Image {
                path: r"C:\wallpapers\clean.png".into(),
                fit: WallpaperFit::Contain,
                darken: 0.35,
                blur: 4.5,
            }
        );

        // 5. 切回纯色 -> 自定义纯色必须原封不动保留！
        sc.switch_background_kind(BackgroundKind::Solid);
        assert_eq!(sc.background, BackgroundConfig::Solid { color: [12, 34, 56] });

        // 6. 切回渐变 -> 自定义渐变与网格必须原封不动保留！
        sc.switch_background_kind(BackgroundKind::Gradient);
        assert_eq!(
            sc.background,
            BackgroundConfig::Gradient {
                top_left: [1, 2, 3],
                bottom_right: [4, 5, 6],
                subtle_grid: true,
            }
        );

        // 7. 序列化落盘再重载，记忆同样保留！
        let tmp = std::env::temp_dir().join("deskcloak_unit_test_bg_mem.json");
        cfg.save_to_path(&tmp).expect("save");
        let mut reloaded = AppConfig::load_from_path(&tmp).expect("load");
        let _ = std::fs::remove_file(&tmp);
        reloaded
            .active_scene_mut()
            .switch_background_kind(BackgroundKind::Image);
        assert_eq!(
            reloaded.active_scene().background,
            BackgroundConfig::Image {
                path: r"C:\wallpapers\clean.png".into(),
                fit: WallpaperFit::Contain,
                darken: 0.35,
                blur: 4.5,
            }
        );
    }

    #[test]
    fn test_monitor_disable_all_does_not_re_enable_all() {
        let mut cfg = AppConfig::default();
        assert!(cfg.is_monitor_enabled(r"\\.\DISPLAY1"));
        assert!(cfg.is_monitor_enabled(r"\\.\DISPLAY2"));
        cfg.set_monitor_enabled(r"\\.\DISPLAY1", false);
        cfg.set_monitor_enabled(r"\\.\DISPLAY2", false);
        assert!(!cfg.is_monitor_enabled(r"\\.\DISPLAY1"));
        assert!(!cfg.is_monitor_enabled(r"\\.\DISPLAY2"));
        cfg.set_monitor_enabled(r"\\.\DISPLAY1", true);
        assert!(cfg.is_monitor_enabled(r"\\.\DISPLAY1"));
        assert!(!cfg.is_monitor_enabled(r"\\.\DISPLAY2"));
    }

    #[test]
    fn test_desktop_icon_grid_vertical_ordering_and_collision() {
        let grid = DesktopIconGrid::from_monitor(1920, 1080, 0, 0, 1920, 1032, 0, 0, (76, 100));
        assert_eq!(grid.rows, 10);
        assert_eq!(grid.cols, 25);

        let mut items = Vec::new();
        // 连续放置 12 个图标，前 10 个纵向排满第 0 列，第 11、12 个自动换到第 1 列第 0、1 行！
        for i in 0..12u64 {
            let (col, row) = grid.first_free_slot(&items);
            if i < 10 {
                assert_eq!((col, row), (0, i as usize));
            } else {
                assert_eq!((col, row), (1, (i - 10) as usize));
            }
            let (x, y) = grid.slot_to_norm(col, row);
            items.push(DesktopItem {
                id: i + 1,
                x,
                y,
                w: grid.cell_w,
                h: grid.cell_h,
                opacity: 1.0,
                visible: true,
                locked: false,
                kind: ItemKind::FakeIcon {
                    label: format!("图标{i}"),
                    icon: IconSource::Builtin {
                        icon: BuiltinIcon::Folder,
                    },
                    text_color: [255, 255, 255],
                },
            });
        }

        // 碰撞避让测试：目标格 (0,0) 已被占，必须返回相邻空位而非 (0,0)
        let alt = grid.nearest_free_slot(&items, (0, 0), None);
        assert_ne!(alt, (0, 0));
    }

    #[test]
    fn test_legacy_json_without_bg_memory_loads_cleanly() {
        let legacy = r#"{
            "enabled": true,
            "active_scene_id": "s1",
            "next_item_id": 10,
            "scenes": [{
                "id": "s1",
                "name": "老配置",
                "background": { "kind": "Solid", "color": [99, 88, 77] },
                "items": []
            }]
        }"#;
        let tmp = std::env::temp_dir().join("deskcloak_unit_test_legacy.json");
        std::fs::write(&tmp, legacy).unwrap();
        let cfg = AppConfig::load_from_path(&tmp).expect("legacy load");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(cfg.ui_theme, UiTheme::Light);
        assert_eq!(cfg.active_scene().bg_memory.solid_color, [99, 88, 77]);
    }

    #[test]
    fn test_config_path_uses_system_temp_dir_and_migrates_legacy() {
        let expected_dir = std::env::temp_dir().join("DeskCloak");
        assert_eq!(AppConfig::config_dir(), expected_dir);
        assert_eq!(
            AppConfig::config_path(),
            expected_dir.join("deskcloak_config.json")
        );

        let sandbox = std::env::temp_dir().join("deskcloak_unit_test_migration");
        let _ = std::fs::remove_dir_all(&sandbox);
        let legacy_path = sandbox.join("old_portable_config.json");
        let target_path = sandbox.join("migrated").join("deskcloak_config.json");

        let mut old_cfg = AppConfig {
            ui_theme: UiTheme::Dark,
            ..Default::default()
        };
        old_cfg.active_scene_mut().name = "迁移验证方案".into();
        old_cfg.save_to_path(&legacy_path).expect("write legacy");

        let loaded =
            AppConfig::load_with_migration(&target_path, std::slice::from_ref(&legacy_path));
        assert_eq!(loaded.ui_theme, UiTheme::Dark);
        assert_eq!(loaded.active_scene().name, "迁移验证方案");
        assert!(target_path.exists(), "migrated config must be persisted to target path");

        let persisted = AppConfig::load_from_path(&target_path).expect("reload migrated");
        assert_eq!(persisted.active_scene().name, "迁移验证方案");

        let _ = std::fs::remove_dir_all(&sandbox);
    }

    #[test]
    fn test_concurrent_config_save_never_corrupts_json() {
        let path = std::env::temp_dir().join("deskcloak_unit_test_concurrent_save.json");
        let _ = std::fs::remove_file(&path);

        let handles: Vec<_> = (0..4)
            .map(|tid| {
                let p = path.clone();
                std::thread::spawn(move || {
                    for iter in 0..20 {
                        let mut cfg = AppConfig::default();
                        cfg.active_scene_mut().name = format!("线程{tid}-第{iter}次");
                        cfg.save_to_path(&p).expect("concurrent save");
                    }
                })
            })
            .collect();

        for h in handles {
            h.join().expect("save worker join");
        }
        let loaded = AppConfig::load_from_path(&path).expect("saved json must stay valid");
        assert!(!loaded.active_scene().name.is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_scene_export_import_roundtrip_and_id_dedup() {
        let mut cfg = AppConfig::default();
        let exported = cfg.active_scene().export_json().expect("export json");
        assert!(exported.contains("\"deskcloak-scene\""));

        let existing_ids: Vec<String> = cfg.scenes.iter().map(|s| s.id.clone()).collect();
        let imported = ScenePreset::import_json(&exported, &mut || cfg.alloc_id(), &existing_ids)
            .expect("import json");
        assert_ne!(imported.id, "clean_desk", "imported scene id must avoid collision");
        assert_eq!(imported.name, "极简清净桌面");
        assert_eq!(imported.items.len(), cfg.active_scene().items.len());
        // 每个导入摆件都获得了全新唯一 ID（>= 100）
        assert!(imported.items.iter().all(|it| it.id >= 100));
    }

    #[test]
    fn test_scene_history_undo_redo_and_capacity() {
        let mut history = SceneHistory::new(3);
        let base = AppConfig::default().active_scene().clone();
        let mut s1 = base.clone();
        s1.name = "第1步".into();
        let mut s2 = base.clone();
        s2.name = "第2步".into();
        let mut s3 = base.clone();
        s3.name = "第3步".into();
        let mut s4 = base.clone();
        s4.name = "第4步".into();

        history.record(base.clone());
        history.record(base.clone()); // 连续重复不入栈
        history.record(s1.clone());
        history.record(s2.clone());
        history.record(s3.clone()); // 超出容量 3，挤出最早的 base
        assert!(history.can_undo());
        assert!(!history.can_redo());

        let cur = history.undo(s4.clone()).expect("undo to s3");
        assert_eq!(cur.name, "第3步");
        assert!(history.can_redo());
        let cur = history.undo(cur).expect("undo to s2");
        assert_eq!(cur.name, "第2步");
        let cur = history.undo(cur).expect("undo to s1");
        assert_eq!(cur.name, "第1步");
        assert!(history.undo(cur.clone()).is_none(), "capacity 3 evicted base");

        let cur = history.redo(cur).expect("redo to s2");
        assert_eq!(cur.name, "第2步");
        let cur = history.redo(cur).expect("redo to s3");
        assert_eq!(cur.name, "第3步");
        let cur = history.redo(cur).expect("redo to s4");
        assert_eq!(cur.name, "第4步");
        assert!(!history.can_redo());
    }
}
