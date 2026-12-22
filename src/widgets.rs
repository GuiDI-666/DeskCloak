use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};

/// DeskCloak Graphite 中性石墨色阶（严格遵循低噪导播台美学，彻底杜绝浅色白块回灌）
pub mod palette {
    use egui::Color32;

    pub const BG_DEEPEST: Color32 = Color32::from_rgb(15, 15, 16); // #0F0F10 顶栏/深底
    pub const BG_CANVAS: Color32 = Color32::from_rgb(12, 12, 14); // #0C0C0E 中央画布工作台
    pub const BG_PANEL: Color32 = Color32::from_rgb(20, 20, 22); // #141416 左右侧栏
    pub const BG_CARD: Color32 = Color32::from_rgb(25, 25, 28); // #19191C 卡片表面
    pub const BG_RAISED: Color32 = Color32::from_rgb(34, 34, 38); // #222226 控件默认底
    pub const BG_HOVER: Color32 = Color32::from_rgb(44, 44, 50); // #2C2C32 悬浮底
    pub const BG_ACTIVE: Color32 = Color32::from_rgb(54, 54, 62); // #36363E 按下/激活底
    pub const BG_INPUT: Color32 = Color32::from_rgb(16, 16, 19); // #101013 输入框深槽

    pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 38, 43); // #26262B 极细分割线
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(56, 56, 64); // #383840 控件描边

    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(237, 237, 240); // #EDEDF0 主文字
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(161, 161, 170); // #A1A1AA 次文字
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(113, 113, 122); // #71717A 弱文字/图标

    pub const ACCENT: Color32 = Color32::from_rgb(59, 130, 246); // #3B82F6 选框与聚焦强调
    pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(24, 52, 98, 95);
    pub const POSITIVE: Color32 = Color32::from_rgb(76, 195, 138); // #4CC38A 护航运行信号绿
    pub const DANGER: Color32 = Color32::from_rgb(229, 72, 77); // #E5484D 删除/退出警示
    pub const PRIMARY_BTN_BG: Color32 = Color32::from_rgb(237, 237, 240); // 象牙白主按钮
    pub const PRIMARY_BTN_FG: Color32 = Color32::from_rgb(15, 15, 16); // 深墨主按钮文字
}

/// 统一 1.4px 线性矢量图标集（彻底替代粗糙文字与方括号按钮）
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
}

/// 在指定中心绘制抗锯齿矢量图标
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.42;
    let st = Stroke::new(1.4_f32, color);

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
            // 清晰笔身（斜向菱形框 + 底部基准线）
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
    }
}

/// 品牌极简几何标志（双层屏幕隐身意象，纯扁平双色调，零 AI 渐变光晕）
pub fn paint_brand_mark(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(7), palette::BG_RAISED);
    p.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, palette::BORDER_STRONG),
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
        Stroke::new(1.3_f32, palette::TEXT_SECONDARY),
        StrokeKind::Middle,
    );
    p.rect_filled(front, CornerRadius::same(2), palette::POSITIVE);
}

/// 现代丝滑拨动开关（替代丑陋的方形 checkbox）
pub fn toggle_switch(ui: &mut Ui, on: &mut bool, accent: Color32) -> Response {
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
        lerp_u8(palette::BG_ACTIVE.r(), accent.r(), how_on),
        lerp_u8(palette::BG_ACTIVE.g(), accent.g(), how_on),
        lerp_u8(palette::BG_ACTIVE.b(), accent.b(), how_on),
    );
    p.rect_filled(rect, CornerRadius::same(radius as u8), bg);
    if !*on {
        p.rect_stroke(
            rect,
            CornerRadius::same(radius as u8),
            Stroke::new(1.0_f32, palette::BORDER_STRONG),
            StrokeKind::Inside,
        );
    }
    let knob_r = radius - 3.0;
    let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
    p.circle_filled(Pos2::new(knob_x, rect.center().y), knob_r, Color32::WHITE);
    resp
}

/// 精致的幽灵矢量图标按钮（用于图层行操作、顶栏辅助按钮）
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    tint: Color32,
    hover_tint: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = resp.hovered();
    let active = resp.is_pointer_button_down_on();
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), palette::BG_ACTIVE);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), palette::BG_HOVER);
    }
    let col = if hovered || active { hover_tint } else { tint };
    paint_icon(ui.painter(), rect.shrink(size * 0.14), icon, col);
    resp.on_hover_text(tooltip)
}

/// 现代暗色卡片按钮（带左侧统一矢量图标 + 文字，用于“添加摆件”面板）
pub fn tool_tile_button(ui: &mut Ui, icon: Icon, label: &str, width: f32) -> Response {
    let desired = Vec2::new(width, 34.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if resp.is_pointer_button_down_on() {
        palette::BG_ACTIVE
    } else if resp.hovered() {
        palette::BG_HOVER
    } else {
        palette::BG_RAISED
    };
    let border = if resp.hovered() {
        palette::BORDER_STRONG
    } else {
        palette::BORDER_SUBTLE
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    let icon_rect = Rect::from_min_size(Pos2::new(rect.left() + 9.0, rect.top() + 9.0), Vec2::splat(16.0));
    paint_icon(
        p,
        icon_rect,
        icon,
        if resp.hovered() {
            palette::TEXT_PRIMARY
        } else {
            palette::TEXT_SECONDARY
        },
    );
    p.text(
        Pos2::new(icon_rect.right() + 7.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        palette::TEXT_PRIMARY,
    );
    resp
}

/// 现代高对比主操作按钮（象牙白底 + 深墨字，带可选矢量图标）
pub fn primary_button(ui: &mut Ui, icon: Option<Icon>, label: &str, height: f32) -> Response {
    let text_w = label.chars().count() as f32 * 12.5;
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let desired = Vec2::new((text_w + icon_w + 24.0).max(76.0), height);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if resp.is_pointer_button_down_on() {
        Color32::from_rgb(205, 205, 212)
    } else if resp.hovered() {
        Color32::from_rgb(250, 250, 252)
    } else {
        palette::PRIMARY_BTN_BG
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), bg);
    let content_w = text_w + icon_w;
    let mut x = rect.center().x - content_w * 0.5;
    if let Some(ic) = icon {
        let ir = Rect::from_min_size(Pos2::new(x, rect.center().y - 7.5), Vec2::splat(15.0));
        paint_icon(p, ir, ic, palette::PRIMARY_BTN_FG);
        x += 18.0;
    }
    p.text(
        Pos2::new(x + text_w * 0.5, rect.center().y),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        palette::PRIMARY_BTN_FG,
    );
    resp
}

/// 次级按钮（深石墨抬起底 + 极细 1px 描边 + 高清晰浅字）
pub fn secondary_button(ui: &mut Ui, label: &str, width: Option<f32>, height: f32) -> Response {
    let est_w = width.unwrap_or_else(|| (label.chars().count() as f32 * 12.5 + 22.0).max(60.0));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(est_w, height), Sense::click());
    let bg = if resp.is_pointer_button_down_on() {
        palette::BG_ACTIVE
    } else if resp.hovered() {
        palette::BG_HOVER
    } else {
        palette::BG_RAISED
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(7), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, palette::BORDER_STRONG),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        palette::TEXT_PRIMARY,
    );
    resp
}

/// 现代分段选择器（Segmented Control：深槽底 + 抬起高亮选中块）
pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, &str, &str)],
    height: f32,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(palette::BG_INPUT)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .stroke(Stroke::new(1.0_f32, palette::BORDER_SUBTLE))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, label, tip) in options {
                    let selected = *current == val;
                    let w = (label.chars().count() as f32 * 12.0 + 20.0).max(56.0);
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height - 6.0), Sense::click());
                    let p = ui.painter();
                    if selected {
                        p.rect_filled(rect, CornerRadius::same(6), palette::BG_RAISED);
                        p.rect_stroke(
                            rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, palette::BORDER_STRONG),
                            StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        p.rect_filled(
                            rect,
                            CornerRadius::same(6),
                            Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                        );
                    }
                    p.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(12.0),
                        if selected {
                            palette::TEXT_PRIMARY
                        } else {
                            palette::TEXT_SECONDARY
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

/// 卡片分组容器（右侧检视器核心载体）
pub fn inspector_card<R>(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(palette::BG_CARD)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0_f32, palette::BORDER_SUBTLE))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .size(12.0)
                        .strong()
                        .color(palette::TEXT_SECONDARY),
                );
                ui.add_space(8.0);
            }
            add_contents(ui)
        })
        .inner
}

/// 优雅的无白框精致滑块（上行：左名称 + 右精确数值；下行：纤细轨道 + 圆形握柄）
pub fn custom_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    value_fmt: impl Fn(f32) -> String,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(palette::TEXT_SECONDARY));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(value_fmt(*value))
                    .size(12.0)
                    .monospace()
                    .color(palette::TEXT_PRIMARY),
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
    // 轨道底槽
    p.rect_filled(
        Rect::from_min_max(Pos2::new(track_l, cy - 2.0), Pos2::new(track_r, cy + 2.0)),
        CornerRadius::same(2),
        palette::BG_ACTIVE,
    );
    // 已填充段
    p.rect_filled(
        Rect::from_min_max(Pos2::new(track_l, cy - 2.0), Pos2::new(kx, cy + 2.0)),
        CornerRadius::same(2),
        palette::TEXT_PRIMARY,
    );
    // 精致圆形握柄
    let knob_r = if resp.hovered() || resp.dragged() { 6.5 } else { 5.5 };
    p.circle_filled(Pos2::new(kx, cy), knob_r, Color32::WHITE);
    p.circle_stroke(
        Pos2::new(kx, cy),
        knob_r,
        Stroke::new(1.5_f32, palette::BG_DEEPEST),
    );

    changed
}

/// 精致的渐配色卡片按钮（双色可视化直观预览）
pub fn gradient_swatch_card(
    ui: &mut Ui,
    name: &str,
    c1: [u8; 3],
    c2: [u8; 3],
    selected: bool,
    width: f32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let p = ui.painter();
    let bg = if selected {
        palette::BG_ACTIVE
    } else if resp.hovered() {
        palette::BG_HOVER
    } else {
        palette::BG_RAISED
    };
    p.rect_filled(rect, CornerRadius::same(7), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(
            1.0_f32,
            if selected {
                palette::ACCENT
            } else {
                palette::BORDER_SUBTLE
            },
        ),
        StrokeKind::Inside,
    );

    // 左侧双色斜拼色卡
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
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
        StrokeKind::Inside,
    );

    p.text(
        Pos2::new(sw.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.0),
        palette::TEXT_PRIMARY,
    );
    resp
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}
