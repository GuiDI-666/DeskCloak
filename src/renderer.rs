use crate::model::{
    BackgroundConfig, BuiltinIcon, DesktopItem, IconSource, ItemKind, ScenePreset, WallpaperFit,
};
use crate::icons::{extract_file_icon_rgba, render_builtin_icon, rounded_rect_path};
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use chrono::Local;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap,
    PixmapPaint, Point, PremultipliedColorU8, Rect, SpreadMode, Stroke, Transform,
};

/// 加载系统自带中文字体字节（跨平台自动探测 Windows / macOS / Linux），供渲染器与 egui 共用一份内存
pub fn load_system_cjk_font_bytes() -> Option<Arc<Vec<u8>>> {
    #[cfg(target_os = "windows")]
    let candidates: &[&str] = &[
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\Deng.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
    ];
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &[
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/Library/Fonts/Arial Unicode.ttf",
    ];
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let candidates: &[&str] = &[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if FontVec::try_from_vec_and_index(bytes.clone(), 0).is_ok() {
                return Some(Arc::new(bytes));
            }
        }
    }
    None
}

fn load_bold_font_bytes() -> Option<Vec<u8>> {
    #[cfg(target_os = "windows")]
    let candidates: &[&str] = &[
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\msyhbd.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
    ];
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &[
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Medium.ttc",
    ];
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let candidates: &[&str] = &[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Bold.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if FontVec::try_from_vec_and_index(bytes.clone(), 0).is_ok() {
                return Some(bytes);
            }
        }
    }
    None
}

/// 按文件魔数自动探测格式加载图片（兼容“假后缀”如 .jpg 实际是 .webp/.png 的常见壁纸文件）
pub fn decode_image_by_magic(path: &str) -> Result<image::DynamicImage, String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| format!("无法打开文件：{e}"))?
        .with_guessed_format()
        .map_err(|e| format!("无法识别图片格式：{e}"))?;
    reader
        .decode()
        .map_err(|e| format!("图片解码失败：{e}"))
}

/// 校验本地图片是否可被成功解码，返回 (宽, 高) 或中文错误信息
pub fn probe_image_info(path: &str) -> Result<(u32, u32), String> {
    if path.trim().is_empty() {
        return Err("尚未选择图片文件".into());
    }
    let img = decode_image_by_magic(path)?;
    Ok((img.width(), img.height()))
}

fn file_stamp(path: &str) -> (u64, u64) {
    if let Ok(meta) = std::fs::metadata(path) {
        let len = meta.len();
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        (len, mtime)
    } else {
        (0, 0)
    }
}

#[derive(Clone, PartialEq)]
struct BgCacheKey {
    bg: BackgroundConfig,
    file_sig: (u64, u64),
    width: u32,
    height: u32,
}

/// 统一高清 2D 渲染器：负责把 ScenePreset 渲染成像素帧（用于真实假桌面层与编辑器预览）
pub struct DesktopRenderer {
    font_regular: Option<FontVec>,
    font_bold: Option<FontVec>,
    bg_cache: Option<(BgCacheKey, Pixmap)>,
    raw_image_cache: HashMap<(String, u64, u64), Arc<Pixmap>>,
    file_icon_cache: HashMap<String, Option<Arc<Pixmap>>>,
    builtin_icon_cache: HashMap<(u8, u32), Arc<Pixmap>>,
}

impl DesktopRenderer {
    pub fn new(shared_font_bytes: Option<Arc<Vec<u8>>>) -> Self {
        let font_regular = shared_font_bytes
            .and_then(|b| FontVec::try_from_vec_and_index((*b).clone(), 0).ok());
        let font_bold = load_bold_font_bytes()
            .and_then(|b| FontVec::try_from_vec_and_index(b, 0).ok());
        Self {
            font_regular,
            font_bold,
            bg_cache: None,
            raw_image_cache: HashMap::new(),
            file_icon_cache: HashMap::new(),
            builtin_icon_cache: HashMap::new(),
        }
    }

    pub fn render_scene(&mut self, scene: &ScenePreset, width: u32, height: u32) -> Pixmap {
        let w = width.max(64);
        let h = height.max(64);
        let mut canvas = self.get_or_render_background(&scene.background, w, h);

        let scale = (h as f32 / 1080.0).max(0.35);

        for item in &scene.items {
            if !item.visible || item.opacity <= 0.01 {
                continue;
            }
            self.render_item(&mut canvas, item, w as f32, h as f32, scale);
        }

        canvas
    }

    /// 将 tiny-skia 预乘 RGBA Pixmap 转换为 Win32 32bpp Top-Down BGRA 字节（完全不透明）
    #[allow(dead_code)]
    pub fn pixmap_to_bgra(pm: &Pixmap, out: &mut Vec<u8>) {
        let len = (pm.width() * pm.height() * 4) as usize;
        if out.len() != len {
            out.resize(len, 255);
        }
        for (i, px) in pm.pixels().iter().enumerate() {
            let off = i * 4;
            out[off] = px.blue();
            out[off + 1] = px.green();
            out[off + 2] = px.red();
            out[off + 3] = 255;
        }
    }

    /// 将 tiny-skia 预乘 RGBA Pixmap 转换为标准 RGBA 字节（供 egui 纹理预览）
    pub fn pixmap_to_rgba(pm: &Pixmap) -> Vec<u8> {
        let mut out = vec![255u8; (pm.width() * pm.height() * 4) as usize];
        for (i, px) in pm.pixels().iter().enumerate() {
            let off = i * 4;
            out[off] = px.red();
            out[off + 1] = px.green();
            out[off + 2] = px.blue();
            out[off + 3] = 255;
        }
        out
    }

    fn get_or_render_background(&mut self, bg: &BackgroundConfig, w: u32, h: u32) -> Pixmap {
        let file_sig = match bg {
            BackgroundConfig::Image { path, .. } => file_stamp(path),
            _ => (0, 0),
        };
        let key = BgCacheKey {
            bg: bg.clone(),
            file_sig,
            width: w,
            height: h,
        };
        if let Some((cached_key, cached_pm)) = &self.bg_cache {
            if *cached_key == key {
                return cached_pm.clone();
            }
        }

        let mut pm = Pixmap::new(w, h).unwrap();
        match bg {
            BackgroundConfig::Solid { color } => {
                pm.fill(Color::from_rgba8(color[0], color[1], color[2], 255));
            }
            BackgroundConfig::Gradient {
                top_left,
                bottom_right,
                subtle_grid,
            } => {
                if let Some(shader) = LinearGradient::new(
                    Point::from_xy(0.0, 0.0),
                    Point::from_xy(w as f32, h as f32),
                    vec![
                        GradientStop::new(
                            0.0,
                            Color::from_rgba8(top_left[0], top_left[1], top_left[2], 255),
                        ),
                        GradientStop::new(
                            1.0,
                            Color::from_rgba8(bottom_right[0], bottom_right[1], bottom_right[2], 255),
                        ),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    let paint = Paint {
                        shader,
                        ..Default::default()
                    };
                    if let Some(rect) = Rect::from_xywh(0.0, 0.0, w as f32, h as f32) {
                        pm.fill_rect(rect, &paint, Transform::identity(), None);
                    }
                }
                if *subtle_grid {
                    draw_subtle_grid(&mut pm, w, h);
                }
            }
            BackgroundConfig::Image {
                path,
                fit,
                darken,
                blur,
            } => {
                pm.fill(Color::from_rgba8(14, 17, 24, 255));
                if let Some(src) = self.load_image_pixmap(path) {
                    let working = if *blur > 0.4 {
                        fast_blur_pixmap(&src, *blur)
                    } else {
                        (*src).clone()
                    };
                    draw_fitted_pixmap(&mut pm, &working, *fit);
                }
                if *darken > 0.01 {
                    let alpha = (darken.clamp(0.0, 0.85) * 255.0) as u8;
                    let mut paint = Paint::default();
                    paint.set_color(Color::from_rgba8(0, 0, 0, alpha));
                    if let Some(rect) = Rect::from_xywh(0.0, 0.0, w as f32, h as f32) {
                        pm.fill_rect(rect, &paint, Transform::identity(), None);
                    }
                }
            }
        }

        self.bg_cache = Some((key, pm.clone()));
        pm
    }

    fn load_image_pixmap(&mut self, path: &str) -> Option<Arc<Pixmap>> {
        if path.trim().is_empty() {
            return None;
        }
        let (len, mtime) = file_stamp(path);
        let cache_key = (path.to_string(), len, mtime);
        if let Some(pm) = self.raw_image_cache.get(&cache_key) {
            return Some(pm.clone());
        }
        let loaded = decode_image_by_magic(path).ok().and_then(|img| {
            let rgba = img.to_rgba8();
            let (iw, ih) = rgba.dimensions();
            rgba_to_premul_pixmap(iw, ih, rgba.as_raw()).map(Arc::new)
        });
        if let Some(pm) = loaded {
            if self.raw_image_cache.len() > 32 {
                self.raw_image_cache.clear();
            }
            self.raw_image_cache.insert(cache_key, pm.clone());
            Some(pm)
        } else {
            None
        }
    }

    fn load_file_icon_pixmap(&mut self, path: &str) -> Option<Arc<Pixmap>> {
        if path.trim().is_empty() {
            return None;
        }
        if let Some(entry) = self.file_icon_cache.get(path) {
            return entry.clone();
        }
        let loaded = extract_file_icon_rgba(path)
            .and_then(|(w, h, rgba, _)| rgba_to_premul_pixmap(w, h, &rgba).map(Arc::new));
        if self.file_icon_cache.len() > 64 {
            self.file_icon_cache.clear();
        }
        self.file_icon_cache.insert(path.to_string(), loaded.clone());
        loaded
    }

    fn get_builtin_icon(&mut self, icon: BuiltinIcon, size: u32) -> Arc<Pixmap> {
        let sz = size.clamp(24, 192);
        let key = (icon as u8, sz);
        if let Some(pm) = self.builtin_icon_cache.get(&key) {
            return pm.clone();
        }
        let pm = Arc::new(render_builtin_icon(icon, sz));
        if self.builtin_icon_cache.len() > 64 {
            self.builtin_icon_cache.clear();
        }
        self.builtin_icon_cache.insert(key, pm.clone());
        pm
    }

    fn render_item(
        &mut self,
        canvas: &mut Pixmap,
        item: &DesktopItem,
        cw: f32,
        ch: f32,
        scale: f32,
    ) {
        let x = item.x * cw;
        let y = item.y * ch;
        let w = (item.w * cw).max(16.0);
        let h = (item.h * ch).max(16.0);
        let op = item.opacity.clamp(0.0, 1.0);

        match &item.kind {
            ItemKind::ZonePanel {
                title,
                bg_color,
                border_color,
                title_color,
                corner_radius,
            } => {
                let rad = corner_radius * scale;
                // 柔和外影
                fill_rounded_rect(
                    canvas,
                    x,
                    y + 4.0 * scale,
                    w,
                    h,
                    rad,
                    Color::from_rgba8(0, 0, 0, (48.0 * op) as u8),
                );
                // 卡片底板
                fill_rounded_rect(
                    canvas,
                    x,
                    y,
                    w,
                    h,
                    rad,
                    Color::from_rgba8(
                        bg_color[0],
                        bg_color[1],
                        bg_color[2],
                        (bg_color[3] as f32 * op) as u8,
                    ),
                );
                // 顶栏细分割带
                let header_h = (34.0 * scale).min(h * 0.35);
                if !title.trim().is_empty() {
                    fill_rounded_rect(
                        canvas,
                        x + 1.0,
                        y + 1.0,
                        (w - 2.0).max(1.0),
                        header_h,
                        rad,
                        Color::from_rgba8(255, 255, 255, (14.0 * op) as u8),
                    );
                    let font_px = 14.5 * scale;
                    self.draw_text_line(
                        canvas,
                        title.trim(),
                        x + 14.0 * scale,
                        y + (header_h - font_px) * 0.5 - 1.0 * scale,
                        w - 28.0 * scale,
                        font_px,
                        [title_color[0], title_color[1], title_color[2], (235.0 * op) as u8],
                        true,
                        false,
                        false,
                    );
                }
                stroke_rounded_rect(
                    canvas,
                    x + 0.5,
                    y + 0.5,
                    (w - 1.0).max(1.0),
                    (h - 1.0).max(1.0),
                    rad,
                    Color::from_rgba8(
                        border_color[0],
                        border_color[1],
                        border_color[2],
                        (border_color[3] as f32 * op) as u8,
                    ),
                    1.2 * scale,
                );
            }

            ItemKind::FakeIcon {
                label,
                icon,
                text_color,
            } => {
                // 严格对齐 Windows 11 原生中等图标比例：1080p 下 48×48 居中图标 + 底部两行柔和投影标签
                let icon_size = (48.0 * scale).min(w * 0.72).min(h * 0.56).clamp(24.0, 128.0);
                let icon_x = x + (w - icon_size) * 0.5;
                let icon_y = y + 6.0 * scale;

                let icon_pm: Option<Arc<Pixmap>> = match icon {
                    IconSource::Builtin { icon } => {
                        Some(self.get_builtin_icon(*icon, icon_size.round() as u32))
                    }
                    IconSource::FilePath { path } => self.load_file_icon_pixmap(path).or_else(|| {
                        Some(self.get_builtin_icon(BuiltinIcon::Document, icon_size.round() as u32))
                    }),
                };

                if let Some(pm) = icon_pm {
                    draw_pixmap_in_rect(canvas, &pm, icon_x, icon_y, icon_size, icon_size, op, 0.0);
                }

                // Windows 11 桌面风格 12px 居中换行标签（最多 2 行）+ 原生双层黑投影
                let font_px = (12.0 * scale).clamp(7.5, 26.0);
                let text_y = icon_y + icon_size + 4.0 * scale;
                let max_text_h = (y + h - text_y).max(font_px * 2.5);
                self.draw_text_wrapped(
                    canvas,
                    label,
                    x + 1.0 * scale,
                    text_y,
                    (w - 2.0 * scale).max(20.0),
                    max_text_h,
                    font_px,
                    [text_color[0], text_color[1], text_color[2], (255.0 * op) as u8],
                    false,
                    true,
                    true,
                );
            }

            ItemKind::ImageSticker {
                path,
                corner_radius,
                shadow,
            } => {
                let rad = corner_radius * scale;
                if *shadow {
                    fill_rounded_rect(
                        canvas,
                        x + 2.0 * scale,
                        y + 6.0 * scale,
                        w,
                        h,
                        rad,
                        Color::from_rgba8(0, 0, 0, (70.0 * op) as u8),
                    );
                }
                if let Some(pm) = self.load_image_pixmap(path) {
                    draw_pixmap_in_rect(canvas, &pm, x, y, w, h, op, rad);
                } else {
                    fill_rounded_rect(
                        canvas,
                        x,
                        y,
                        w,
                        h,
                        rad,
                        Color::from_rgba8(30, 41, 59, (190.0 * op) as u8),
                    );
                    stroke_rounded_rect(
                        canvas,
                        x + 1.0,
                        y + 1.0,
                        (w - 2.0).max(1.0),
                        (h - 2.0).max(1.0),
                        rad,
                        Color::from_rgba8(148, 163, 184, (140.0 * op) as u8),
                        1.5 * scale,
                    );
                    self.draw_text_line(
                        canvas,
                        "请选择图片文件",
                        x + 8.0 * scale,
                        y + h * 0.5 - 8.0 * scale,
                        (w - 16.0 * scale).max(20.0),
                        14.0 * scale,
                        [180, 195, 215, (230.0 * op) as u8],
                        false,
                        true,
                        false,
                    );
                }
            }

            ItemKind::TextCard {
                title,
                body,
                text_color,
                bg_color,
                font_size,
                corner_radius,
                show_background,
            } => {
                let rad = corner_radius * scale;
                if *show_background {
                    fill_rounded_rect(
                        canvas,
                        x,
                        y + 5.0 * scale,
                        w,
                        h,
                        rad,
                        Color::from_rgba8(0, 0, 0, (62.0 * op) as u8),
                    );
                    fill_rounded_rect(
                        canvas,
                        x,
                        y,
                        w,
                        h,
                        rad,
                        Color::from_rgba8(
                            bg_color[0],
                            bg_color[1],
                            bg_color[2],
                            (bg_color[3] as f32 * op) as u8,
                        ),
                    );
                    stroke_rounded_rect(
                        canvas,
                        x + 0.5,
                        y + 0.5,
                        (w - 1.0).max(1.0),
                        (h - 1.0).max(1.0),
                        rad,
                        Color::from_rgba8(255, 255, 255, (28.0 * op) as u8),
                        1.0 * scale,
                    );
                }

                let pad_x = 16.0 * scale;
                let pad_y = 14.0 * scale;
                let mut cur_y = y + pad_y;
                let inner_w = (w - pad_x * 2.0).max(24.0);
                let title_px = (font_size * 1.18 * scale).clamp(11.0, 72.0);
                let body_px = (font_size * 0.88 * scale).clamp(10.0, 56.0);

                if !title.trim().is_empty() {
                    self.draw_text_line(
                        canvas,
                        title.trim(),
                        x + pad_x,
                        cur_y,
                        inner_w,
                        title_px,
                        [text_color[0], text_color[1], text_color[2], (255.0 * op) as u8],
                        true,
                        false,
                        !*show_background,
                    );
                    cur_y += title_px * 1.45;
                }

                if !body.trim().is_empty() {
                    let rem_h = (y + h - pad_y - cur_y).max(body_px * 1.2);
                    self.draw_text_wrapped(
                        canvas,
                        body,
                        x + pad_x,
                        cur_y,
                        inner_w,
                        rem_h,
                        body_px,
                        [text_color[0], text_color[1], text_color[2], (218.0 * op) as u8],
                        false,
                        false,
                        !*show_background,
                    );
                }
            }

            ItemKind::ClockWidget {
                text_color,
                bg_color,
                show_seconds,
                show_date,
                show_background,
            } => {
                let rad = 16.0 * scale;
                if *show_background {
                    fill_rounded_rect(
                        canvas,
                        x,
                        y + 5.0 * scale,
                        w,
                        h,
                        rad,
                        Color::from_rgba8(0, 0, 0, (60.0 * op) as u8),
                    );
                    fill_rounded_rect(
                        canvas,
                        x,
                        y,
                        w,
                        h,
                        rad,
                        Color::from_rgba8(
                            bg_color[0],
                            bg_color[1],
                            bg_color[2],
                            (bg_color[3] as f32 * op) as u8,
                        ),
                    );
                    stroke_rounded_rect(
                        canvas,
                        x + 0.5,
                        y + 0.5,
                        (w - 1.0).max(1.0),
                        (h - 1.0).max(1.0),
                        rad,
                        Color::from_rgba8(255, 255, 255, (28.0 * op) as u8),
                        1.0 * scale,
                    );
                }

                let now = Local::now();
                let time_str = if *show_seconds {
                    now.format("%H:%M:%S").to_string()
                } else {
                    now.format("%H:%M").to_string()
                };
                let weekday_zh = match now.format("%u").to_string().as_str() {
                    "1" => "星期一",
                    "2" => "星期二",
                    "3" => "星期三",
                    "4" => "星期四",
                    "5" => "星期五",
                    "6" => "星期六",
                    _ => "星期日",
                };
                let date_str = format!("{} {}", now.format("%Y年%m月%d日"), weekday_zh);

                let time_px = (h * if *show_date { 0.44 } else { 0.54 })
                    .min(w * if *show_seconds { 0.21 } else { 0.30 })
                    .clamp(16.0, 96.0);
                let date_px = (time_px * 0.34).clamp(11.0, 28.0);

                let total_h = if *show_date {
                    time_px + date_px * 1.65
                } else {
                    time_px
                };
                let start_y = y + (h - total_h) * 0.5 - 2.0 * scale;

                self.draw_text_line(
                    canvas,
                    &time_str,
                    x + 8.0 * scale,
                    start_y,
                    (w - 16.0 * scale).max(20.0),
                    time_px,
                    [text_color[0], text_color[1], text_color[2], (255.0 * op) as u8],
                    true,
                    true,
                    !*show_background,
                );

                if *show_date {
                    self.draw_text_line(
                        canvas,
                        &date_str,
                        x + 8.0 * scale,
                        start_y + time_px * 1.18,
                        (w - 16.0 * scale).max(20.0),
                        date_px,
                        [text_color[0], text_color[1], text_color[2], (195.0 * op) as u8],
                        false,
                        true,
                        !*show_background,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_line(
        &self,
        canvas: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        max_w: f32,
        px_size: f32,
        rgba: [u8; 4],
        bold: bool,
        center: bool,
        shadow: bool,
    ) {
        let Some(font) = self.pick_font(bold) else {
            return;
        };
        let scale = PxScale::from(px_size.max(8.0));
        let scaled = font.as_scaled(scale);
        let clipped = clip_line_to_width(text, &scaled, max_w);
        let line_w = measure_line_width(&clipped, &scaled);
        let draw_x = if center {
            x + ((max_w - line_w) * 0.5).max(0.0)
        } else {
            x
        };
        let baseline = y + scaled.ascent();

        if shadow {
            rasterize_line(
                canvas,
                font,
                scale,
                &clipped,
                draw_x + 1.0,
                baseline + 1.5,
                [0, 0, 0, (rgba[3] as f32 * 0.78) as u8],
            );
            rasterize_line(
                canvas,
                font,
                scale,
                &clipped,
                draw_x,
                baseline + 1.0,
                [0, 0, 0, (rgba[3] as f32 * 0.55) as u8],
            );
        }
        rasterize_line(canvas, font, scale, &clipped, draw_x, baseline, rgba);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_wrapped(
        &self,
        canvas: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        max_w: f32,
        max_h: f32,
        px_size: f32,
        rgba: [u8; 4],
        bold: bool,
        center: bool,
        shadow: bool,
    ) {
        let Some(font) = self.pick_font(bold) else {
            return;
        };
        let scale = PxScale::from(px_size.max(8.0));
        let scaled = font.as_scaled(scale);
        let line_step = (scaled.ascent() - scaled.descent() + scaled.line_gap()).max(px_size * 1.22);

        let mut lines = Vec::new();
        for paragraph in text.lines() {
            if paragraph.is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut cur = String::new();
            let mut cur_w = 0.0f32;
            for ch in paragraph.chars() {
                let adv = scaled.h_advance(font.glyph_id(ch));
                if !cur.is_empty() && cur_w + adv > max_w {
                    lines.push(cur);
                    cur = String::new();
                    cur_w = 0.0;
                }
                cur.push(ch);
                cur_w += adv;
            }
            if !cur.is_empty() {
                lines.push(cur);
            }
        }

        let max_lines = (max_h / line_step).floor().max(1.0) as usize;
        for (idx, line) in lines.into_iter().take(max_lines).enumerate() {
            let ly = y + idx as f32 * line_step;
            let line_w = measure_line_width(&line, &scaled);
            let draw_x = if center {
                x + ((max_w - line_w) * 0.5).max(0.0)
            } else {
                x
            };
            let baseline = ly + scaled.ascent();
            if shadow {
                rasterize_line(
                    canvas,
                    font,
                    scale,
                    &line,
                    draw_x + 1.0,
                    baseline + 1.4,
                    [0, 0, 0, (rgba[3] as f32 * 0.80) as u8],
                );
            }
            rasterize_line(canvas, font, scale, &line, draw_x, baseline, rgba);
        }
    }

    fn pick_font(&self, bold: bool) -> Option<&FontVec> {
        if bold {
            self.font_bold.as_ref().or(self.font_regular.as_ref())
        } else {
            self.font_regular.as_ref().or(self.font_bold.as_ref())
        }
    }
}

fn measure_line_width<F: Font>(text: &str, scaled: &ab_glyph::PxScaleFont<&F>) -> f32 {
    let mut w = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let gid = scaled.font().glyph_id(ch);
        if let Some(p) = prev {
            w += scaled.kern(p, gid);
        }
        w += scaled.h_advance(gid);
        prev = Some(gid);
    }
    w
}

fn clip_line_to_width<F: Font>(text: &str, scaled: &ab_glyph::PxScaleFont<&F>, max_w: f32) -> String {
    let mut out = String::new();
    let mut w = 0.0f32;
    for ch in text.chars() {
        let adv = scaled.h_advance(scaled.font().glyph_id(ch));
        if w + adv > max_w && !out.is_empty() {
            out.pop();
            out.push('…');
            break;
        }
        out.push(ch);
        w += adv;
    }
    out
}

fn rasterize_line(
    canvas: &mut Pixmap,
    font: &FontVec,
    scale: PxScale,
    text: &str,
    start_x: f32,
    baseline_y: f32,
    rgba: [u8; 4],
) {
    if rgba[3] == 0 {
        return;
    }
    let scaled = font.as_scaled(scale);
    let cw = canvas.width() as i32;
    let ch = canvas.height() as i32;
    let pixels = canvas.pixels_mut();
    let src_r = rgba[0] as f32;
    let src_g = rgba[1] as f32;
    let src_b = rgba[2] as f32;
    let base_a = rgba[3] as f32 / 255.0;

    let mut caret_x = start_x;
    let mut prev = None;

    for ch_val in text.chars() {
        let gid = font.glyph_id(ch_val);
        if let Some(p) = prev {
            caret_x += scaled.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let ox = bounds.min.x as i32;
            let oy = bounds.min.y as i32;
            outlined.draw(|gx, gy, cov| {
                let a = (cov * base_a).clamp(0.0, 1.0);
                if a <= 0.002 {
                    return;
                }
                let px = ox + gx as i32;
                let py = oy + gy as i32;
                if px < 0 || py < 0 || px >= cw || py >= ch {
                    return;
                }
                let idx = (py * cw + px) as usize;
                let dst = pixels[idx];
                let inv = 1.0 - a;
                let nr = (src_r * a + dst.red() as f32 * inv).round().clamp(0.0, 255.0) as u8;
                let ng = (src_g * a + dst.green() as f32 * inv).round().clamp(0.0, 255.0) as u8;
                let nb = (src_b * a + dst.blue() as f32 * inv).round().clamp(0.0, 255.0) as u8;
                let na = ((a * 255.0) + dst.alpha() as f32 * inv).round().clamp(0.0, 255.0) as u8;
                if let Some(c) = PremultipliedColorU8::from_rgba(nr, ng, nb, na) {
                    pixels[idx] = c;
                }
            });
        }
        caret_x += scaled.h_advance(gid);
        prev = Some(gid);
    }
}

fn fill_rounded_rect(canvas: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        canvas.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_rounded_rect(
    canvas: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: Color,
    width: f32,
) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint {
            anti_alias: true,
            ..Default::default()
        };
        paint.set_color(color);
        let stroke = Stroke {
            width,
            ..Default::default()
        };
        canvas.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn draw_subtle_grid(canvas: &mut Pixmap, w: u32, h: u32) {
    let step = ((h as f32 / 18.0).round() as i32).max(32);
    let mut pb = PathBuilder::new();
    let mut x = step;
    while x < w as i32 {
        pb.move_to(x as f32, 0.0);
        pb.line_to(x as f32, h as f32);
        x += step;
    }
    let mut y = step;
    while y < h as i32 {
        pb.move_to(0.0, y as f32);
        pb.line_to(w as f32, y as f32);
        y += step;
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(255, 255, 255, 11));
        let stroke = Stroke {
            width: 1.0,
            ..Default::default()
        };
        canvas.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

fn draw_fitted_pixmap(dst: &mut Pixmap, src: &Pixmap, fit: WallpaperFit) {
    let dw = dst.width() as f32;
    let dh = dst.height() as f32;
    let sw = src.width().max(1) as f32;
    let sh = src.height().max(1) as f32;

    let (sx, sy, tx, ty) = match fit {
        WallpaperFit::Stretch => (dw / sw, dh / sh, 0.0, 0.0),
        WallpaperFit::Cover => {
            let s = (dw / sw).max(dh / sh);
            (s, s, (dw - sw * s) * 0.5, (dh - sh * s) * 0.5)
        }
        WallpaperFit::Contain => {
            let s = (dw / sw).min(dh / sh);
            (s, s, (dw - sw * s) * 0.5, (dh - sh * s) * 0.5)
        }
    };

    let tf = Transform::from_scale(sx, sy).post_translate(tx, ty);
    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: tiny_skia::BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };
    dst.draw_pixmap(0, 0, src.as_ref(), &paint, tf, None);
}

#[allow(clippy::too_many_arguments)]
fn draw_pixmap_in_rect(
    dst: &mut Pixmap,
    src: &Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
    corner_radius: f32,
) {
    let sw = src.width().max(1) as f32;
    let sh = src.height().max(1) as f32;
    let sx = w / sw;
    let sy = h / sh;
    let tf = Transform::from_scale(sx, sy).post_translate(x, y);

    if corner_radius <= 0.5 {
        let paint = PixmapPaint {
            opacity,
            blend_mode: tiny_skia::BlendMode::SourceOver,
            quality: FilterQuality::Bilinear,
        };
        dst.draw_pixmap(0, 0, src.as_ref(), &paint, tf, None);
    } else if let Some(path) = rounded_rect_path(x, y, w, h, corner_radius) {
        let paint = Paint {
            anti_alias: true,
            shader: tiny_skia::Pattern::new(
                src.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Bilinear,
                opacity,
                tf,
            ),
            ..Default::default()
        };
        dst.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn rgba_to_premul_pixmap(w: u32, h: u32, rgba: &[u8]) -> Option<Pixmap> {
    let mut pm = Pixmap::new(w, h)?;
    let pixels = pm.pixels_mut();
    for (i, chunk) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if i >= pixels.len() {
            break;
        }
        let a = chunk[3] as u32;
        let r = ((chunk[0] as u32 * a + 127) / 255) as u8;
        let g = ((chunk[1] as u32 * a + 127) / 255) as u8;
        let b = ((chunk[2] as u32 * a + 127) / 255) as u8;
        if let Some(c) = PremultipliedColorU8::from_rgba(r, g, b, chunk[3]) {
            pixels[i] = c;
        }
    }
    Some(pm)
}

/// 快速降采样可分离模糊，避免高分辨率壁纸拖动模糊滑块卡顿
fn fast_blur_pixmap(src: &Pixmap, radius: f32) -> Pixmap {
    let dw = (src.width() / 4).max(32);
    let dh = (src.height() / 4).max(32);
    let mut small = Pixmap::new(dw, dh).unwrap();
    let tf = Transform::from_scale(dw as f32 / src.width() as f32, dh as f32 / src.height() as f32);
    small.draw_pixmap(
        0,
        0,
        src.as_ref(),
        &PixmapPaint {
            opacity: 1.0,
            blend_mode: tiny_skia::BlendMode::Source,
            quality: FilterQuality::Bilinear,
        },
        tf,
        None,
    );

    let r = (radius * 0.7).round().clamp(1.0, 14.0) as i32;
    let mut buf: Vec<[u32; 3]> = small
        .pixels()
        .iter()
        .map(|p| [p.red() as u32, p.green() as u32, p.blue() as u32])
        .collect();
    let mut tmp = buf.clone();
    let wi = dw as i32;
    let hi = dh as i32;

    for _ in 0..2 {
        // Horizontal pass
        for y in 0..hi {
            for x in 0..wi {
                let mut sum = [0u32; 3];
                let mut cnt = 0u32;
                let x0 = (x - r).max(0);
                let x1 = (x + r).min(wi - 1);
                for sx in x0..=x1 {
                    let p = buf[(y * wi + sx) as usize];
                    sum[0] += p[0];
                    sum[1] += p[1];
                    sum[2] += p[2];
                    cnt += 1;
                }
                tmp[(y * wi + x) as usize] = [sum[0] / cnt, sum[1] / cnt, sum[2] / cnt];
            }
        }
        // Vertical pass
        for y in 0..hi {
            for x in 0..wi {
                let mut sum = [0u32; 3];
                let mut cnt = 0u32;
                let y0 = (y - r).max(0);
                let y1 = (y + r).min(hi - 1);
                for sy in y0..=y1 {
                    let p = tmp[(sy * wi + x) as usize];
                    sum[0] += p[0];
                    sum[1] += p[1];
                    sum[2] += p[2];
                    cnt += 1;
                }
                buf[(y * wi + x) as usize] = [sum[0] / cnt, sum[1] / cnt, sum[2] / cnt];
            }
        }
    }

    for (px, v) in small.pixels_mut().iter_mut().zip(buf.iter()) {
        if let Some(c) = PremultipliedColorU8::from_rgba(v[0] as u8, v[1] as u8, v[2] as u8, 255) {
            *px = c;
        }
    }
    small
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BackgroundConfig, BackgroundMemory, ScenePreset, WallpaperFit};

    #[test]
    fn test_magic_format_wallpaper_and_scene_render() {
        // 生成一张真实 PNG 图片，但故意存成 .jpg 假后缀，验证魔数探测能正常解码渲染
        let mut img = image::RgbaImage::new(64, 64);
        for px in img.pixels_mut() {
            *px = image::Rgba([220, 60, 40, 255]);
        }
        let fake_jpg = std::env::temp_dir().join("deskcloak_test_png_named_as.jpg");
        let mut png_bytes = Vec::new();
        {
            let mut cursor = std::io::Cursor::new(&mut png_bytes);
            img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();
        }
        std::fs::write(&fake_jpg, &png_bytes).unwrap();

        let path_str = fake_jpg.to_string_lossy().to_string();
        let (w, h) = probe_image_info(&path_str).expect("probe mismatched extension image");
        assert_eq!((w, h), (64, 64));

        let mut renderer = DesktopRenderer::new(None);
        let scene = ScenePreset {
            id: "t".into(),
            name: "test".into(),
            background: BackgroundConfig::Image {
                path: path_str,
                fit: WallpaperFit::Cover,
                darken: 0.0,
                blur: 0.0,
            },
            bg_memory: BackgroundMemory::default(),
            items: Vec::new(),
        };
        let pm = renderer.render_scene(&scene, 128, 72);
        let _ = std::fs::remove_file(&fake_jpg);
        let mid = pm.pixel(64, 36).unwrap();
        assert!(mid.red() > 200 && mid.green() < 80 && mid.blue() < 60, "expected red wallpaper pixel, got {:?}", mid);
    }
}
