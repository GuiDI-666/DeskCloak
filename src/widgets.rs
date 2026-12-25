use crate::model::UiTheme;
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};

/// 动态双主题设计色板（支持清爽浅色 Light 与低噪深色 Dark 实时无缝切换）
#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub bg_deepest: Color32,
    pub bg_canvas: Color32,
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub bg_raised: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,
    pub bg_input: Color32,
    pub bg_segment_track: Color32,
    pub bg_segment_selected: Color32,
    pub row_hover_tint: Color32,
    pub dot_grid_color: Color32,
    pub monitor_bezel_fill: Color32,

    pub border_subtle: Color32,
    pub border_strong: Color32,

    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,

    pub accent: Color32,
    pub accent_soft: Color32,
    pub positive: Color32,
    pub danger: Color32,
    pub primary_btn_bg: Color32,
    pub primary_btn_hover: Color32,
    pub primary_btn_active: Color32,
    pub primary_btn_fg: Color32,
    pub switch_track_off: Color32,
    pub slider_track_bg: Color32,
    pub slider_fill: Color32,
    pub slider_knob_ring: Color32,
}

impl ThemePalette {
    pub fn for_theme(theme: UiTheme) -> Self {
        match theme {
            UiTheme::Light => Self::light(),
            UiTheme::Dark => Self::dark(),
        }
    }

    /// 清爽通透浅色模式（高对比炭黑字 + 纯白分组卡片 + 极简中性浅灰底，久看不累）
    pub const fn light() -> Self {
        Self {
            is_dark: false,
            bg_deepest: Color32::from_rgb(244, 245, 247),        // #F4F5F7 顶栏/标题栏
            bg_canvas: Color32::from_rgb(233, 236, 241),         // #E9ECF1 中央工作台
            bg_panel: Color32::from_rgb(248, 249, 251),          // #F8F9FB 侧栏
            bg_card: Color32::from_rgb(255, 255, 255),           // #FFFFFF 纯白卡片
            bg_raised: Color32::from_rgb(241, 243, 247),         // #F1F3F7 按钮底
            bg_hover: Color32::from_rgb(230, 234, 241),          // #E6EAF1 悬浮底
            bg_active: Color32::from_rgb(218, 224, 234),         // #DAE0EA 按下底
            bg_input: Color32::from_rgb(255, 255, 255),          // #FFFFFF 输入框
            bg_segment_track: Color32::from_rgb(232, 235, 241),  // #E8EBF1 分段底槽
            bg_segment_selected: Color32::from_rgb(255, 255, 255), // #FFFFFF 选中滑块
            row_hover_tint: Color32::from_rgb(238, 241, 246),
            dot_grid_color: Color32::from_rgb(206, 212, 222),
            monitor_bezel_fill: Color32::from_rgb(28, 32, 40),

            border_subtle: Color32::from_rgb(223, 227, 235),     // #DFE3EB 柔和分割线
            border_strong: Color32::from_rgb(198, 204, 216),     // #C6CCD8 控件边框

            text_primary: Color32::from_rgb(17, 24, 39),         // #111827 清晰炭黑主字
            text_secondary: Color32::from_rgb(63, 73, 89),       // #3F4959 舒适次文字与图标
            text_muted: Color32::from_rgb(100, 110, 126),        // #646E7E 辅助文字

            accent: Color32::from_rgb(37, 99, 235),              // #2563EB 沉稳强调蓝
            accent_soft: Color32::from_rgba_premultiplied(7, 19, 44, 48),
            positive: Color32::from_rgb(22, 163, 74),            // #16A34A 高对比信号绿
            danger: Color32::from_rgb(220, 38, 38),              // #DC2626 清晰警示红
            primary_btn_bg: Color32::from_rgb(24, 27, 34),       // 炭黑主按钮
            primary_btn_hover: Color32::from_rgb(42, 47, 58),
            primary_btn_active: Color32::from_rgb(14, 16, 22),
            primary_btn_fg: Color32::from_rgb(255, 255, 255),
            switch_track_off: Color32::from_rgb(203, 210, 222),
            slider_track_bg: Color32::from_rgb(214, 219, 229),
            slider_fill: Color32::from_rgb(37, 99, 235),
            slider_knob_ring: Color32::from_rgb(148, 163, 184),
        }
    }

    /// 导播台低噪深色模式（提亮图标与次文字可读性）
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            bg_deepest: Color32::from_rgb(15, 15, 16),
            bg_canvas: Color32::from_rgb(12, 12, 14),
            bg_panel: Color32::from_rgb(20, 20, 22),
            bg_card: Color32::from_rgb(26, 26, 30),
            bg_raised: Color32::from_rgb(35, 35, 40),
            bg_hover: Color32::from_rgb(46, 46, 53),
            bg_active: Color32::from_rgb(56, 56, 65),
            bg_input: Color32::from_rgb(16, 16, 19),
            bg_segment_track: Color32::from_rgb(14, 14, 17),
            bg_segment_selected: Color32::from_rgb(39, 39, 45),
            row_hover_tint: Color32::from_rgb(32, 32, 37),
            dot_grid_color: Color32::from_rgb(32, 33, 40),
            monitor_bezel_fill: Color32::from_rgb(26, 26, 30),

            border_subtle: Color32::from_rgb(40, 40, 46),
            border_strong: Color32::from_rgb(62, 62, 72),

            text_primary: Color32::from_rgb(242, 242, 246),      // 提亮主字更易读
            text_secondary: Color32::from_rgb(184, 184, 194),    // 提亮次字与图标
            text_muted: Color32::from_rgb(138, 138, 150),        // 提亮辅助字避免发灰

            accent: Color32::from_rgb(59, 130, 246),
            accent_soft: Color32::from_rgba_premultiplied(20, 43, 82, 85),
            positive: Color32::from_rgb(76, 195, 138),
            danger: Color32::from_rgb(239, 83, 80),
            primary_btn_bg: Color32::from_rgb(240, 240, 244),
            primary_btn_hover: Color32::from_rgb(255, 255, 255),
            primary_btn_active: Color32::from_rgb(212, 212, 220),
            primary_btn_fg: Color32::from_rgb(15, 15, 16),
            switch_track_off: Color32::from_rgb(56, 56, 65),
            slider_track_bg: Color32::from_rgb(56, 56, 65),
            slider_fill: Color32::from_rgb(240, 240, 244),
            slider_knob_ring: Color32::from_rgb(15, 15, 16),
        }
    }
}

/// 统一 1.55px 高清晰线性矢量图标集
#[derive(Clone, Copy)]
pub enum Icon {
    Plus,
    Copy,
    Trash,
    Edit,
    Eye,
    EyeOff,
    Lock,
    Unlock,
    ArrowUp,
    ArrowDown,
    Folder,
    AppWindow,
    Image,
    Type,
    Clock,
    Layout,
    Camera,
    MinimizeTray,
    Power,
    Sun,
    Moon,
    Undo,
    Redo,
    Shield,
    Monitor,
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.42;
    let st = Stroke::new(1.55_f32, color);

    match icon {
        Icon::Plus => {
            painter.line_segment([Pos2::new(c.x - s, c.y), Pos2::new(c.x + s, c.y)], st);
            painter.line_segment([Pos2::new(c.x, c.y - s), Pos2::new(c.x, c.y + s)], st);
        }
        Icon::Copy => {
            let r1 = Rect::from_min_max(
                Pos2::new(c.x - s * 0.25, c.y - s * 0.25),
                Pos2::new(c.x + s, c.y + s),
            );
            painter.rect_stroke(r1, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(c.x - s, c.y + s * 0.35), Pos2::new(c.x - s, c.y - s)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - s, c.y - s), Pos2::new(c.x + s * 0.35, c.y - s)],
                st,
            );
        }
        Icon::Trash => {
            painter.line_segment(
                [Pos2::new(c.x - s * 0.95, c.y - s * 0.55), Pos2::new(c.x + s * 0.95, c.y - s * 0.55)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - s * 0.35, c.y - s * 0.95), Pos2::new(c.x + s * 0.35, c.y - s * 0.95)],
                st,
            );
            let body = Rect::from_min_max(
                Pos2::new(c.x - s * 0.68, c.y - s * 0.55),
                Pos2::new(c.x + s * 0.68, c.y + s * 0.95),
            );
            painter.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(c.x - s * 0.22, c.y - s * 0.15), Pos2::new(c.x - s * 0.22, c.y + s * 0.55)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + s * 0.22, c.y - s * 0.15), Pos2::new(c.x + s * 0.22, c.y + s * 0.55)],
                st,
            );
        }
        Icon::Edit => {
            let pen = vec![
                Pos2::new(c.x - s * 0.72, c.y + s * 0.72),
                Pos2::new(c.x - s * 0.72, c.y + s * 0.22),
                Pos2::new(c.x + s * 0.32, c.y - s * 0.82),
                Pos2::new(c.x + s * 0.82, c.y - s * 0.32),
                Pos2::new(c.x - s * 0.22, c.y + s * 0.72),
                Pos2::new(c.x - s * 0.72, c.y + s * 0.72),
            ];
            painter.add(Shape::line(pen, st));
            painter.line_segment(
                [Pos2::new(c.x + s * 0.08, c.y - s * 0.58), Pos2::new(c.x + s * 0.58, c.y - s * 0.08)],
                st,
            );
        }
        Icon::Eye => {
            let pts_top = vec![
                Pos2::new(c.x - s, c.y),
                Pos2::new(c.x - s * 0.45, c.y - s * 0.58),
                Pos2::new(c.x + s * 0.45, c.y - s * 0.58),
                Pos2::new(c.x + s, c.y),
            ];
            let pts_bot = vec![
                Pos2::new(c.x - s, c.y),
                Pos2::new(c.x - s * 0.45, c.y + s * 0.58),
                Pos2::new(c.x + s * 0.45, c.y + s * 0.58),
                Pos2::new(c.x + s, c.y),
            ];
            painter.add(Shape::line(pts_top, st));
            painter.add(Shape::line(pts_bot, st));
            painter.circle_filled(c, s * 0.28, color);
        }
        Icon::EyeOff => {
            painter.line_segment(
                [Pos2::new(c.x - s * 0.85, c.y - s * 0.85), Pos2::new(c.x + s * 0.85, c.y + s * 0.85)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - s * 0.9, c.y), Pos2::new(c.x - s * 0.3, c.y + s * 0.45)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + s * 0.3, c.y - s * 0.45), Pos2::new(c.x + s * 0.9, c.y)],
                st,
            );
        }
        Icon::Lock => {
            let body = Rect::from_min_max(
                Pos2::new(c.x - s * 0.72, c.y - s * 0.1),
                Pos2::new(c.x + s * 0.72, c.y + s * 0.9),
            );
            painter.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Middle);
            let arc = vec![
                Pos2::new(c.x - s * 0.42, c.y - s * 0.1),
                Pos2::new(c.x - s * 0.42, c.y - s * 0.72),
                Pos2::new(c.x + s * 0.42, c.y - s * 0.72),
                Pos2::new(c.x + s * 0.42, c.y - s * 0.1),
            ];
            painter.add(Shape::line(arc, st));
        }
        Icon::Unlock => {
            let body = Rect::from_min_max(
                Pos2::new(c.x - s * 0.72, c.y - s * 0.1),
                Pos2::new(c.x + s * 0.72, c.y + s * 0.9),
            );
            painter.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Middle);
            let arc = vec![
                Pos2::new(c.x - s * 0.42, c.y - s * 0.1),
                Pos2::new(c.x - s * 0.42, c.y - s * 0.72),
                Pos2::new(c.x + s * 0.42, c.y - s * 0.72),
            ];
            painter.add(Shape::line(arc, st));
        }
        Icon::ArrowUp => {
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.75), Pos2::new(c.x, c.y + s * 0.8)], st);
            painter.line_segment(
                [Pos2::new(c.x - s * 0.55, c.y - s * 0.2), Pos2::new(c.x, c.y - s * 0.75)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + s * 0.55, c.y - s * 0.2), Pos2::new(c.x, c.y - s * 0.75)],
                st,
            );
        }
        Icon::ArrowDown => {
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.8), Pos2::new(c.x, c.y + s * 0.75)], st);
            painter.line_segment(
                [Pos2::new(c.x - s * 0.55, c.y + s * 0.2), Pos2::new(c.x, c.y + s * 0.75)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + s * 0.55, c.y + s * 0.2), Pos2::new(c.x, c.y + s * 0.75)],
                st,
            );
        }
        Icon::Folder => {
            let pts = vec![
                Pos2::new(c.x - s, c.y - s * 0.72),
                Pos2::new(c.x - s * 0.22, c.y - s * 0.72),
                Pos2::new(c.x, c.y - s * 0.42),
                Pos2::new(c.x + s, c.y - s * 0.42),
                Pos2::new(c.x + s, c.y + s * 0.78),
                Pos2::new(c.x - s, c.y + s * 0.78),
                Pos2::new(c.x - s, c.y - s * 0.72),
            ];
            painter.add(Shape::line(pts, st));
        }
        Icon::AppWindow => {
            let r = Rect::from_center_size(c, Vec2::new(s * 1.9, s * 1.65));
            painter.rect_stroke(r, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(r.left(), r.top() + s * 0.5), Pos2::new(r.right(), r.top() + s * 0.5)],
                st,
            );
        }
        Icon::Image => {
            let r = Rect::from_center_size(c, Vec2::new(s * 1.9, s * 1.65));
            painter.rect_stroke(r, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.circle_filled(Pos2::new(r.left() + s * 0.52, r.top() + s * 0.52), s * 0.2, color);
            let mtn = vec![
                Pos2::new(r.left() + 2.0, r.bottom() - 2.0),
                Pos2::new(c.x - s * 0.15, c.y + s * 0.05),
                Pos2::new(c.x + s * 0.22, c.y + s * 0.35),
                Pos2::new(c.x + s * 0.55, c.y - s * 0.05),
                Pos2::new(r.right() - 2.0, r.bottom() - 2.0),
            ];
            painter.add(Shape::line(mtn, st));
        }
        Icon::Type => {
            painter.line_segment(
                [Pos2::new(c.x - s * 0.8, c.y - s * 0.75), Pos2::new(c.x + s * 0.8, c.y - s * 0.75)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y - s * 0.75), Pos2::new(c.x, c.y + s * 0.85)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - s * 0.35, c.y + s * 0.85), Pos2::new(c.x + s * 0.35, c.y + s * 0.85)],
                st,
            );
        }
        Icon::Clock => {
            painter.circle_stroke(c, s * 0.92, st);
            painter.line_segment([c, Pos2::new(c.x, c.y - s * 0.5)], st);
            painter.line_segment([c, Pos2::new(c.x + s * 0.42, c.y + s * 0.18)], st);
        }
        Icon::Layout => {
            let r = Rect::from_center_size(c, Vec2::new(s * 1.85, s * 1.75));
            painter.rect_stroke(r, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(r.left(), r.top() + s * 0.55), Pos2::new(r.right(), r.top() + s * 0.55)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - s * 0.15, r.top() + s * 0.55), Pos2::new(c.x - s * 0.15, r.bottom())],
                st,
            );
        }
        Icon::Camera => {
            let body = Rect::from_min_max(
                Pos2::new(c.x - s, c.y - s * 0.5),
                Pos2::new(c.x + s, c.y + s * 0.85),
            );
            painter.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.circle_stroke(Pos2::new(c.x, c.y + s * 0.18), s * 0.36, st);
            painter.line_segment(
                [Pos2::new(c.x - s * 0.4, c.y - s * 0.5), Pos2::new(c.x - s * 0.2, c.y - s * 0.82)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - s * 0.2, c.y - s * 0.82), Pos2::new(c.x + s * 0.2, c.y - s * 0.82)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + s * 0.2, c.y - s * 0.82), Pos2::new(c.x + s * 0.4, c.y - s * 0.5)],
                st,
            );
        }
        Icon::MinimizeTray => {
            painter.line_segment(
                [Pos2::new(c.x - s * 0.85, c.y + s * 0.65), Pos2::new(c.x + s * 0.85, c.y + s * 0.65)],
                st,
            );
            painter.line_segment([Pos2::new(c.x, c.y - s * 0.8), Pos2::new(c.x, c.y + s * 0.25)], st);
            painter.line_segment(
                [Pos2::new(c.x - s * 0.45, c.y - s * 0.15), Pos2::new(c.x, c.y + s * 0.25)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + s * 0.45, c.y - s * 0.15), Pos2::new(c.x, c.y + s * 0.25)],
                st,
            );
        }
        Icon::Power => {
            painter.line_segment(
                [Pos2::new(c.x, c.y - s * 0.95), Pos2::new(c.x, c.y - s * 0.1)],
                st,
            );
            let mut pts = Vec::with_capacity(14);
            for i in 0..=12 {
                let ang = -0.35 * std::f32::consts::PI
                    + (i as f32 / 12.0) * (1.7 * std::f32::consts::PI);
                pts.push(Pos2::new(c.x + ang.cos() * s * 0.82, c.y + ang.sin() * s * 0.82));
            }
            painter.add(Shape::line(pts, st));
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.46, st);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let r1 = s * 0.72;
                let r2 = s * 0.98;
                painter.line_segment(
                    [
                        Pos2::new(c.x + ang.cos() * r1, c.y + ang.sin() * r1),
                        Pos2::new(c.x + ang.cos() * r2, c.y + ang.sin() * r2),
                    ],
                    st,
                );
            }
        }
        Icon::Moon => {
            let mut pts = Vec::with_capacity(14);
            for i in 0..=12 {
                let ang = -0.25 * std::f32::consts::PI
                    + (i as f32 / 12.0) * (1.42 * std::f32::consts::PI);
                pts.push(Pos2::new(c.x + ang.cos() * s * 0.82, c.y + ang.sin() * s * 0.82));
            }
            painter.add(Shape::line(pts, st));
            let mut inner = Vec::with_capacity(10);
            for i in 0..=8 {
                let ang = 0.08 * std::f32::consts::PI
                    + (i as f32 / 8.0) * (0.85 * std::f32::consts::PI);
                inner.push(Pos2::new(
                    c.x + s * 0.28 + ang.cos() * s * 0.56,
                    c.y - s * 0.24 + ang.sin() * s * 0.56,
                ));
            }
            painter.add(Shape::line(inner, st));
        }
        Icon::Undo => {
            // 简洁左弯撤销箭头
            painter.line_segment(
                [Pos2::new(c.x - s * 0.82, c.y - s * 0.2), Pos2::new(c.x - s * 0.32, c.y - s * 0.72)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - s * 0.82, c.y - s * 0.2), Pos2::new(c.x - s * 0.32, c.y + s * 0.3)],
                st,
            );
            let arc = vec![
                Pos2::new(c.x - s * 0.78, c.y - s * 0.2),
                Pos2::new(c.x + s * 0.28, c.y - s * 0.2),
                Pos2::new(c.x + s * 0.72, c.y + s * 0.05),
                Pos2::new(c.x + s * 0.78, c.y + s * 0.45),
                Pos2::new(c.x + s * 0.42, c.y + s * 0.76),
                Pos2::new(c.x - s * 0.2, c.y + s * 0.76),
            ];
            painter.add(Shape::line(arc, st));
        }
        Icon::Redo => {
            // 简洁右弯重做箭头
            painter.line_segment(
                [Pos2::new(c.x + s * 0.82, c.y - s * 0.2), Pos2::new(c.x + s * 0.32, c.y - s * 0.72)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + s * 0.82, c.y - s * 0.2), Pos2::new(c.x + s * 0.32, c.y + s * 0.3)],
                st,
            );
            let arc = vec![
                Pos2::new(c.x + s * 0.78, c.y - s * 0.2),
                Pos2::new(c.x - s * 0.28, c.y - s * 0.2),
                Pos2::new(c.x - s * 0.72, c.y + s * 0.05),
                Pos2::new(c.x - s * 0.78, c.y + s * 0.45),
                Pos2::new(c.x - s * 0.42, c.y + s * 0.76),
                Pos2::new(c.x + s * 0.2, c.y + s * 0.76),
            ];
            painter.add(Shape::line(arc, st));
        }
        Icon::Shield => {
            // 系统兼容与诊断盾牌图标
            let pts = vec![
                Pos2::new(c.x, c.y - s * 0.92),
                Pos2::new(c.x + s * 0.78, c.y - s * 0.56),
                Pos2::new(c.x + s * 0.72, c.y + s * 0.16),
                Pos2::new(c.x, c.y + s * 0.92),
                Pos2::new(c.x - s * 0.72, c.y + s * 0.16),
                Pos2::new(c.x - s * 0.78, c.y - s * 0.56),
                Pos2::new(c.x, c.y - s * 0.92),
            ];
            painter.add(Shape::line(pts, st));
            // 盾内短勾
            let chk = vec![
                Pos2::new(c.x - s * 0.32, c.y + s * 0.02),
                Pos2::new(c.x - s * 0.06, c.y + s * 0.28),
                Pos2::new(c.x + s * 0.38, c.y - s * 0.22),
            ];
            painter.add(Shape::line(chk, st));
        }
        Icon::Monitor => {
            let scr = Rect::from_min_max(
                Pos2::new(c.x - s * 0.92, c.y - s * 0.75),
                Pos2::new(c.x + s * 0.92, c.y + s * 0.38),
            );
            painter.rect_stroke(scr, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.line_segment(
                [Pos2::new(c.x, c.y + s * 0.38), Pos2::new(c.x, c.y + s * 0.8)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x - s * 0.48, c.y + s * 0.8), Pos2::new(c.x + s * 0.48, c.y + s * 0.8)],
                st,
            );
        }
    }
}

pub fn paint_brand_mark(ui: &mut Ui, pal: &ThemePalette, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(7), pal.bg_card);
    p.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, pal.border_strong),
        StrokeKind::Inside,
    );
    let back = Rect::from_min_size(
        Pos2::new(rect.left() + size * 0.2, rect.top() + size * 0.22),
        Vec2::new(size * 0.44, size * 0.38),
    );
    let front = Rect::from_min_size(
        Pos2::new(rect.left() + size * 0.36, rect.top() + size * 0.4),
        Vec2::new(size * 0.44, size * 0.38),
    );
    p.rect_stroke(
        back,
        CornerRadius::same(2),
        Stroke::new(1.4_f32, pal.text_secondary),
        StrokeKind::Middle,
    );
    p.rect_filled(front, CornerRadius::same(2), pal.positive);
}

pub fn toggle_switch(ui: &mut Ui, pal: &ThemePalette, on: &mut bool, accent: Color32) -> Response {
    let desired = Vec2::new(36.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let how_on = ui.ctx().animate_bool_responsive(resp.id, *on);
    let p = ui.painter();
    let radius = rect.height() * 0.5;
    let bg = Color32::from_rgb(
        lerp_u8(pal.switch_track_off.r(), accent.r(), how_on),
        lerp_u8(pal.switch_track_off.g(), accent.g(), how_on),
        lerp_u8(pal.switch_track_off.b(), accent.b(), how_on),
    );
    p.rect_filled(rect, CornerRadius::same(radius as u8), bg);
    if !*on {
        p.rect_stroke(
            rect,
            CornerRadius::same(radius as u8),
            Stroke::new(1.0_f32, pal.border_strong),
            StrokeKind::Inside,
        );
    }
    let knob_r = radius - 3.0;
    let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
    p.circle_filled(Pos2::new(knob_x, rect.center().y), knob_r, Color32::WHITE);
    resp
}

pub fn icon_button(
    ui: &mut Ui,
    pal: &ThemePalette,
    icon: Icon,
    size: f32,
    tint: Color32,
    hover_tint: Color32,
    tooltip: &str,
) -> Response {
    icon_button_enabled(ui, pal, icon, size, true, tint, hover_tint, tooltip)
}

#[allow(clippy::too_many_arguments)]
pub fn icon_button_enabled(
    ui: &mut Ui,
    pal: &ThemePalette,
    icon: Icon,
    size: f32,
    enabled: bool,
    tint: Color32,
    hover_tint: Color32,
    tooltip: &str,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let hovered = enabled && resp.hovered();
    let active = enabled && resp.is_pointer_button_down_on();
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), pal.bg_active);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), pal.bg_hover);
    }
    let col = if !enabled {
        Color32::from_rgba_unmultiplied(pal.text_muted.r(), pal.text_muted.g(), pal.text_muted.b(), 110)
    } else if hovered || active {
        hover_tint
    } else {
        tint
    };
    paint_icon(ui.painter(), rect.shrink(size * 0.14), icon, col);
    resp.on_hover_text(tooltip)
}

pub fn tool_tile_button(
    ui: &mut Ui,
    pal: &ThemePalette,
    icon: Icon,
    label: &str,
    width: f32,
) -> Response {
    let desired = Vec2::new(width, 36.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if resp.is_pointer_button_down_on() {
        pal.bg_active
    } else if resp.hovered() {
        pal.bg_hover
    } else {
        pal.bg_card
    };
    let border = if resp.hovered() {
        pal.border_strong
    } else {
        pal.border_subtle
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    let icon_rect =
        Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.top() + 10.0), Vec2::splat(16.0));
    paint_icon(
        p,
        icon_rect,
        icon,
        if resp.hovered() {
            pal.text_primary
        } else {
            pal.text_secondary
        },
    );
    p.text(
        Pos2::new(icon_rect.right() + 7.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        pal.text_primary,
    );
    resp
}

pub fn primary_button(
    ui: &mut Ui,
    pal: &ThemePalette,
    icon: Option<Icon>,
    label: &str,
    height: f32,
) -> Response {
    let text_w = label.chars().count() as f32 * 13.0;
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let desired = Vec2::new((text_w + icon_w + 24.0).max(80.0), height);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if resp.is_pointer_button_down_on() {
        pal.primary_btn_active
    } else if resp.hovered() {
        pal.primary_btn_hover
    } else {
        pal.primary_btn_bg
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), bg);
    let content_w = text_w + icon_w;
    let mut x = rect.center().x - content_w * 0.5;
    if let Some(ic) = icon {
        let ir = Rect::from_min_size(Pos2::new(x, rect.center().y - 7.5), Vec2::splat(15.0));
        paint_icon(p, ir, ic, pal.primary_btn_fg);
        x += 18.0;
    }
    p.text(
        Pos2::new(x + text_w * 0.5, rect.center().y),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        pal.primary_btn_fg,
    );
    resp
}

pub fn secondary_button(
    ui: &mut Ui,
    pal: &ThemePalette,
    label: &str,
    width: Option<f32>,
    height: f32,
) -> Response {
    let est_w = width.unwrap_or_else(|| (label.chars().count() as f32 * 13.0 + 22.0).max(60.0));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(est_w, height), Sense::click());
    let bg = if resp.is_pointer_button_down_on() {
        pal.bg_active
    } else if resp.hovered() {
        pal.bg_hover
    } else {
        pal.bg_raised
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(7), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, pal.border_strong),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        pal.text_primary,
    );
    resp
}

pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    pal: &ThemePalette,
    current: &mut T,
    options: &[(T, &str, &str)],
    height: f32,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(pal.bg_segment_track)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, label, tip) in options {
                    let selected = *current == val;
                    let w = (label.chars().count() as f32 * 12.5 + 22.0).max(58.0);
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(w, height - 6.0), Sense::click());
                    let p = ui.painter();
                    if selected {
                        p.rect_filled(rect, CornerRadius::same(6), pal.bg_segment_selected);
                        p.rect_stroke(
                            rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, pal.border_strong),
                            StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        p.rect_filled(rect, CornerRadius::same(6), pal.row_hover_tint);
                    }
                    p.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(12.5),
                        if selected {
                            pal.text_primary
                        } else {
                            pal.text_secondary
                        },
                    );
                    let resp = if tip.is_empty() {
                        resp
                    } else {
                        resp.on_hover_text(tip)
                    };
                    if resp.clicked() && !selected {
                        *current = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn inspector_card<R>(
    ui: &mut Ui,
    pal: &ThemePalette,
    title: &str,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    Frame::new()
        .fill(pal.bg_card)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .size(12.5)
                        .strong()
                        .color(pal.text_secondary),
                );
                ui.add_space(8.0);
            }
            add_contents(ui)
        })
        .inner
}

pub fn custom_slider(
    ui: &mut Ui,
    pal: &ThemePalette,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    value_fmt: impl Fn(f32) -> String,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5).color(pal.text_secondary));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(value_fmt(*value))
                    .size(12.0)
                    .monospace()
                    .color(pal.text_primary),
            );
        });
    });

    let avail_w = ui.available_width().max(60.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, 18.0), Sense::click_and_drag());
    let min_v = *range.start();
    let max_v = *range.end();
    let span = (max_v - min_v).max(1e-5);

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let pad = 6.0;
            let t = ((pos.x - (rect.left() + pad)) / (rect.width() - pad * 2.0)).clamp(0.0, 1.0);
            let next = min_v + t * span;
            if (*value - next).abs() > 1e-4 {
                *value = next;
                changed = true;
            }
        }
    }

    let t = ((*value - min_v) / span).clamp(0.0, 1.0);
    let pad = 6.0;
    let track_l = rect.left() + pad;
    let track_r = rect.right() - pad;
    let cy = rect.center().y;
    let kx = track_l + (track_r - track_l) * t;

    let p = ui.painter();
    p.rect_filled(
        Rect::from_min_max(Pos2::new(track_l, cy - 2.0), Pos2::new(track_r, cy + 2.0)),
        CornerRadius::same(2),
        pal.slider_track_bg,
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(track_l, cy - 2.0), Pos2::new(kx, cy + 2.0)),
        CornerRadius::same(2),
        pal.slider_fill,
    );
    let knob_r = if resp.hovered() || resp.dragged() { 6.5 } else { 5.5 };
    p.circle_filled(Pos2::new(kx, cy), knob_r, Color32::WHITE);
    p.circle_stroke(
        Pos2::new(kx, cy),
        knob_r,
        Stroke::new(1.5_f32, pal.slider_knob_ring),
    );

    changed
}

pub fn gradient_swatch_card(
    ui: &mut Ui,
    pal: &ThemePalette,
    name: &str,
    c1: [u8; 3],
    c2: [u8; 3],
    selected: bool,
    width: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let p = ui.painter();
    let bg = if selected {
        pal.bg_active
    } else if resp.hovered() {
        pal.bg_hover
    } else {
        pal.bg_raised
    };
    p.rect_filled(rect, CornerRadius::same(7), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(
            1.0_f32,
            if selected {
                pal.accent
            } else {
                pal.border_subtle
            },
        ),
        StrokeKind::Inside,
    );

    let sw = Rect::from_min_size(Pos2::new(rect.left() + 7.0, rect.top() + 7.0), Vec2::splat(18.0));
    p.rect_filled(
        Rect::from_min_max(sw.min, Pos2::new(sw.center().x, sw.bottom())),
        CornerRadius {
            nw: 4,
            sw: 4,
            ne: 0,
            se: 0,
        },
        Color32::from_rgb(c1[0], c1[1], c1[2]),
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(sw.center().x, sw.top()), sw.max),
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: 4,
            se: 4,
        },
        Color32::from_rgb(c2[0], c2[1], c2[2]),
    );
    p.rect_stroke(
        sw,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, pal.border_strong),
        StrokeKind::Inside,
    );

    p.text(
        Pos2::new(sw.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.5),
        pal.text_primary,
    );
    resp
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}
