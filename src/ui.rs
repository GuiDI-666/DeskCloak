use crate::model::{
    AppConfig, BackgroundConfig, BuiltinIcon, DesktopItem, IconSource, ItemKind, LocalViewMode,
    ScenePreset, WallpaperFit,
};
use crate::overlay::{
    apply_immersive_dark_titlebar, capture_monitor_as_recorder, capture_window_rgba,
    find_editor_hwnd, set_window_capture_excluded, MonitorInfo, OverlayEngineHandle, TrayEvent,
};
use crate::renderer::DesktopRenderer;
use crate::widgets::{
    custom_slider, gradient_swatch_card, icon_button, inspector_card, paint_brand_mark, paint_icon,
    palette, primary_button, secondary_button, segmented_control, toggle_switch, tool_tile_button,
    Icon,
};
use crate::win_icon::extract_file_icon_rgba;
use egui::{
    Align2, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions,
    Ui, Vec2, ViewportCommand,
};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
enum DragMode {
    Move {
        item_id: u64,
        offset_x: f32,
        offset_y: f32,
    },
    Resize {
        item_id: u64,
        start_x: f32,
        start_y: f32,
        orig_w: f32,
        orig_h: f32,
    },
}

pub struct DeskCloakApp {
    config: AppConfig,
    engine: OverlayEngineHandle,
    preview_renderer: DesktopRenderer,
    preview_tex: Option<TextureHandle>,
    preview_dirty: bool,
    last_preview_clock_tick: Instant,
    last_engine_push: Instant,
    engine_sync_pending: bool,
    config_save_pending: bool,
    last_save_time: Instant,

    editor_hwnd: isize,
    titlebar_styled: bool,
    applied_editor_affinity: Option<bool>,
    selected_item_id: Option<u64>,
    selected_monitor_idx: usize,
    drag_mode: Option<DragMode>,
    snap_guide_x: Option<f32>,
    snap_guide_y: Option<f32>,
    really_quit: bool,

    // 一键验证录屏视角弹窗
    show_verify_modal: bool,
    verify_tex: Option<TextureHandle>,
    verify_msg: String,

    renaming_scene: bool,
    toast_msg: Option<(String, Instant)>,

    // 仅用于 --ui-shot 实拍验收
    ui_shot_path: Option<String>,
    ui_shot_frames: u32,
}

impl DeskCloakApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: AppConfig,
        engine: OverlayEngineHandle,
        shared_font: Option<Arc<Vec<u8>>>,
        ui_shot_path: Option<String>,
    ) -> Self {
        install_cjk_font_and_graphite_theme(&cc.egui_ctx, shared_font.clone());
        let first_sel = if ui_shot_path.is_some() {
            config.active_scene().items.first().map(|it| it.id)
        } else {
            None
        };

        Self {
            config,
            engine,
            preview_renderer: DesktopRenderer::new(shared_font),
            preview_tex: None,
            preview_dirty: true,
            last_preview_clock_tick: Instant::now(),
            last_engine_push: Instant::now() - Duration::from_secs(1),
            engine_sync_pending: false,
            config_save_pending: false,
            last_save_time: Instant::now(),
            editor_hwnd: 0,
            titlebar_styled: false,
            applied_editor_affinity: None,
            selected_item_id: first_sel,
            selected_monitor_idx: 0,
            drag_mode: None,
            snap_guide_x: None,
            snap_guide_y: None,
            really_quit: false,
            show_verify_modal: false,
            verify_tex: None,
            verify_msg: String::new(),
            renaming_scene: false,
            toast_msg: None,
            ui_shot_path,
            ui_shot_frames: 0,
        }
    }

    fn mark_changed(&mut self, immediate_engine: bool) {
        self.preview_dirty = true;
        self.engine_sync_pending = true;
        self.config_save_pending = true;
        if immediate_engine {
            self.push_to_engine_now();
        }
    }

    fn push_to_engine_now(&mut self) {
        self.engine.apply_config(self.config.clone());
        self.engine_sync_pending = false;
        self.last_engine_push = Instant::now();
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast_msg = Some((msg.into(), Instant::now()));
    }

    fn ensure_editor_hwnd_bound(&mut self, ctx: &egui::Context) {
        if self.editor_hwnd == 0 {
            if let Some(h) = find_editor_hwnd() {
                self.editor_hwnd = h;
                self.engine.bind_ui(h, ctx.clone());
            }
        }
        if self.editor_hwnd != 0 && !self.titlebar_styled {
            apply_immersive_dark_titlebar(self.editor_hwnd);
            self.titlebar_styled = true;
        }
        if self.editor_hwnd != 0
            && self.ui_shot_path.is_none()
            && self.applied_editor_affinity != Some(self.config.exclude_editor_from_capture)
        {
            set_window_capture_excluded(self.editor_hwnd, self.config.exclude_editor_from_capture);
            self.applied_editor_affinity = Some(self.config.exclude_editor_from_capture);
        }
    }

    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        for ev in self.engine.poll_tray_events() {
            match ev {
                TrayEvent::ShowEditor => {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                TrayEvent::ToggleEnabled => {
                    self.config.enabled = !self.config.enabled;
                    self.config_save_pending = true;
                    self.set_toast(if self.config.enabled {
                        "已开启录屏隐身假桌面"
                    } else {
                        "已暂停隐身假桌面"
                    });
                }
                TrayEvent::SetLocalViewMode(mode) => {
                    self.config.local_view_mode = mode;
                    self.config_save_pending = true;
                }
                TrayEvent::SwitchScene(id) => {
                    if self.config.scenes.iter().any(|s| s.id == id) {
                        self.config.active_scene_id = id;
                        self.selected_item_id = None;
                        self.preview_dirty = true;
                        self.config_save_pending = true;
                    }
                }
                TrayEvent::QuitApp => {
                    self.really_quit = true;
                    let _ = self.config.save();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    fn current_monitor<'a>(&mut self, monitors: &'a [MonitorInfo]) -> Option<&'a MonitorInfo> {
        if monitors.is_empty() {
            return None;
        }
        if self.selected_monitor_idx >= monitors.len() {
            self.selected_monitor_idx = 0;
        }
        monitors.get(self.selected_monitor_idx)
    }

    fn refresh_preview_texture(&mut self, ctx: &egui::Context, aspect: f32) {
        let has_clock = self.config.active_scene().items.iter().any(|it| {
            it.visible && matches!(it.kind, ItemKind::ClockWidget { .. })
        });
        if has_clock && self.last_preview_clock_tick.elapsed() >= Duration::from_secs(1) {
            self.preview_dirty = true;
            self.last_preview_clock_tick = Instant::now();
        }
        if !self.preview_dirty && self.preview_tex.is_some() {
            return;
        }

        let pw = 1280u32;
        let ph = ((pw as f32 / aspect.clamp(0.5, 3.5)).round() as u32).clamp(360, 1280);
        let pm = self
            .preview_renderer
            .render_scene(self.config.active_scene(), pw, ph);
        let rgba = DesktopRenderer::pixmap_to_rgba(&pm);
        let img = ColorImage::from_rgba_unmultiplied([pw as usize, ph as usize], &rgba);
        match &mut self.preview_tex {
            Some(tex) => tex.set(img, TextureOptions::LINEAR),
            None => {
                self.preview_tex =
                    Some(ctx.load_texture("deskcloak_preview", img, TextureOptions::LINEAR));
            }
        }
        self.preview_dirty = false;
    }

    fn trigger_verify_capture(&mut self, ctx: &egui::Context, monitors: &[MonitorInfo]) {
        if let Some(mon) = self.current_monitor(monitors).cloned() {
            if let Some((w, h, rgba)) = capture_monitor_as_recorder(&mon) {
                let img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                match &mut self.verify_tex {
                    Some(tex) => tex.set(img, TextureOptions::LINEAR),
                    None => {
                        self.verify_tex = Some(ctx.load_texture(
                            "deskcloak_verify_shot",
                            img,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
                self.verify_msg = format!(
                    "已按录屏采集视角实拍 {}（{} × {}）。若桌面空白处显示自定义假桌面且真实桌面图标未入镜，即说明 OBS 与主流录屏软件均已生效。",
                    mon.display_label, mon.width, mon.height
                );
                self.show_verify_modal = true;
            } else {
                self.set_toast("抓屏验证失败，请稍后重试");
            }
        }
    }

    fn add_item(&mut self, mut item: DesktopItem) {
        let id = self.config.alloc_id();
        item.id = id;
        self.config.active_scene_mut().items.push(item);
        self.selected_item_id = Some(id);
        self.mark_changed(true);
    }

    fn add_dropped_file(&mut self, path: &Path, norm_x: f32, norm_y: f32, as_wallpaper: bool) {
        let path_str = path.to_string_lossy().to_string();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let is_image = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp");

        if is_image && as_wallpaper {
            self.config.active_scene_mut().background = BackgroundConfig::Image {
                path: path_str,
                fit: WallpaperFit::Cover,
                darken: 0.0,
                blur: 0.0,
            };
            self.selected_item_id = None;
            self.mark_changed(true);
            self.set_toast("已设为假桌面壁纸");
            return;
        }

        if is_image {
            let (mut w, mut h) = (0.18f32, 0.22f32);
            if let Ok((iw, ih)) = image::image_dimensions(path) {
                if iw > 0 && ih > 0 {
                    let ratio = ih as f32 / iw as f32;
                    w = 0.18;
                    h = (w * (16.0 / 9.0) * ratio).clamp(0.06, 0.45);
                }
            }
            self.add_item(DesktopItem {
                id: 0,
                x: (norm_x - w * 0.5).clamp(0.0, 1.0 - w),
                y: (norm_y - h * 0.5).clamp(0.0, 1.0 - h),
                w,
                h,
                opacity: 1.0,
                visible: true,
                locked: false,
                kind: ItemKind::ImageSticker {
                    path: path_str,
                    corner_radius: 10.0,
                    shadow: true,
                },
            });
            self.set_toast("已添加图片贴纸（按住 Shift 拖入可设为壁纸）");
        } else {
            let label = extract_file_icon_rgba(&path_str)
                .map(|(_, _, _, name)| name)
                .unwrap_or_else(|| {
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("快捷方式")
                        .to_string()
                });
            let w = 0.052;
            let h = 0.098;
            self.add_item(DesktopItem {
                id: 0,
                x: (norm_x - w * 0.5).clamp(0.0, 1.0 - w),
                y: (norm_y - h * 0.5).clamp(0.0, 1.0 - h),
                w,
                h,
                opacity: 1.0,
                visible: true,
                locked: false,
                kind: ItemKind::FakeIcon {
                    label: label.clone(),
                    icon: IconSource::FilePath { path: path_str },
                    text_color: [244, 247, 252],
                },
            });
            self.set_toast(format!("已提取「{label}」图标并摆放到假桌面"));
        }
    }

    fn delete_selected_item(&mut self) {
        if let Some(id) = self.selected_item_id.take() {
            self.config
                .active_scene_mut()
                .items
                .retain(|it| it.id != id);
            self.mark_changed(true);
        }
    }

    fn duplicate_selected_item(&mut self) {
        let Some(id) = self.selected_item_id else {
            return;
        };
        let cloned = self
            .config
            .active_scene()
            .items
            .iter()
            .find(|it| it.id == id)
            .cloned();
        if let Some(mut item) = cloned {
            item.x = (item.x + 0.025).min(1.0 - item.w);
            item.y = (item.y + 0.035).min(1.0 - item.h);
            self.add_item(item);
        }
    }

    fn move_item_layer(&mut self, id: u64, delta: i32) {
        let items = &mut self.config.active_scene_mut().items;
        if let Some(idx) = items.iter().position(|it| it.id == id) {
            let target = (idx as i32 + delta).clamp(0, (items.len() as i32) - 1) as usize;
            if target != idx {
                let el = items.remove(idx);
                items.insert(target, el);
                self.mark_changed(true);
            }
        }
    }

    // =========================================================================
    // 顶栏：56px 安静导播台顶栏
    // =========================================================================
    fn draw_top_bar(&mut self, ctx: &egui::Context, monitors: &[MonitorInfo]) {
        egui::TopBottomPanel::top("top_bar")
            .exact_height(56.0)
            .frame(
                Frame::new()
                    .fill(palette::BG_DEEPEST)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0_f32, palette::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    // 品牌标志与名称
                    paint_brand_mark(ui, 26.0);
                    ui.label(
                        RichText::new("DeskCloak")
                            .size(15.5)
                            .strong()
                            .color(palette::TEXT_PRIMARY),
                    );

                    top_divider(ui);

                    // Signature：实况信号灯 + 物理拨动开关
                    let status_col = if self.config.enabled {
                        palette::POSITIVE
                    } else {
                        palette::TEXT_MUTED
                    };
                    let status_txt = if self.config.enabled {
                        "隐身护航中"
                    } else {
                        "已暂停"
                    };

                    Frame::new()
                        .fill(palette::BG_CARD)
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin {
                            left: 10,
                            right: 6,
                            top: 4,
                            bottom: 4,
                        })
                        .stroke(Stroke::new(1.0_f32, palette::BORDER_SUBTLE))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let (dot_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter()
                                    .circle_filled(dot_r.center(), 3.8, status_col);
                                ui.label(
                                    RichText::new(status_txt)
                                        .size(12.5)
                                        .color(if self.config.enabled {
                                            palette::TEXT_PRIMARY
                                        } else {
                                            palette::TEXT_SECONDARY
                                        }),
                                );
                                if toggle_switch(ui, &mut self.config.enabled, palette::POSITIVE)
                                    .changed()
                                {
                                    self.mark_changed(true);
                                }
                            });
                        });

                    top_divider(ui);

                    // 本机肉眼视觉分段选择器
                    ui.label(
                        RichText::new("本机所见")
                            .size(12.0)
                            .color(palette::TEXT_MUTED),
                    );
                    if segmented_control(
                        ui,
                        &mut self.config.local_view_mode,
                        &[
                            (
                                LocalViewMode::FullRealDesktop,
                                "完整真桌面",
                                "推荐：你自己看到原本完整的真实桌面与图标，OBS/录屏软件只能看到下方假桌面",
                            ),
                            (
                                LocalViewMode::RealIconsOverFake,
                                "透视真图标",
                                "你自己看到假桌面底图叠加悬浮真实图标，方便对照构图，OBS 依然看不到真图标",
                            ),
                        ],
                        30.0,
                    ) {
                        self.mark_changed(true);
                    }

                    // 右侧主操作与静谧系统按钮
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        if icon_button(
                            ui,
                            Icon::Power,
                            30.0,
                            palette::TEXT_MUTED,
                            palette::DANGER,
                            "彻底退出 DeskCloak（立即撤下假桌面，恢复原状）",
                        )
                        .clicked()
                        {
                            self.really_quit = true;
                            let _ = self.config.save();
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }

                        if icon_button(
                            ui,
                            Icon::MinimizeTray,
                            30.0,
                            palette::TEXT_SECONDARY,
                            palette::TEXT_PRIMARY,
                            "隐藏到系统托盘（假桌面在后台零开销持续运行）",
                        )
                        .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        }

                        if primary_button(ui, Some(Icon::Camera), "验证录屏视角", 32.0)
                            .on_hover_text("按 OBS 同原理实拍屏幕，亲眼确认录屏画面只含干净假桌面")
                            .clicked()
                        {
                            self.trigger_verify_capture(ctx, monitors);
                        }

                        top_divider(ui);

                        if toggle_switch(
                            ui,
                            &mut self.config.exclude_editor_from_capture,
                            palette::ACCENT,
                        )
                        .on_hover_text("开启后，录屏中途打开控制台调整假桌面也不会被 OBS 拍到")
                        .changed()
                        {
                            self.config_save_pending = true;
                        }
                        ui.label(
                            RichText::new("控制台隐身")
                                .size(12.0)
                                .color(palette::TEXT_SECONDARY),
                        );
                    });
                });
            });
    }

    // =========================================================================
    // 左侧栏：252px 方案 + 摆件工具箱 + 零噪音图层树
    // =========================================================================
    fn draw_left_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("left_panel")
            .exact_width(256.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(palette::BG_PANEL)
                    .inner_margin(Margin::same(14))
                    .stroke(Stroke::new(1.0_f32, palette::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                // --- 区块 1：假桌面方案 ---
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("假桌面方案")
                            .size(12.5)
                            .strong()
                            .color(palette::TEXT_SECONDARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if icon_button(
                            ui,
                            Icon::Plus,
                            24.0,
                            palette::TEXT_SECONDARY,
                            palette::TEXT_PRIMARY,
                            "新建空白方案",
                        )
                        .clicked()
                        {
                            let idx = self.config.scenes.len() + 1;
                            let id = format!(
                                "scene_{}_{}",
                                idx,
                                chrono::Local::now().timestamp_millis() % 10000
                            );
                            let sc = ScenePreset {
                                id: id.clone(),
                                name: format!("自定义方案 {idx}"),
                                background: BackgroundConfig::default(),
                                items: Vec::new(),
                            };
                            self.config.scenes.push(sc);
                            self.config.active_scene_id = id;
                            self.selected_item_id = None;
                            self.mark_changed(true);
                        }
                        if icon_button(
                            ui,
                            Icon::Copy,
                            24.0,
                            palette::TEXT_MUTED,
                            palette::TEXT_PRIMARY,
                            "复制当前方案",
                        )
                        .clicked()
                        {
                            let mut copy = self.config.active_scene().clone();
                            copy.id = format!(
                                "scene_copy_{}",
                                chrono::Local::now().timestamp_millis() % 100000
                            );
                            copy.name = format!("{} 副本", copy.name);
                            let id = copy.id.clone();
                            self.config.scenes.push(copy);
                            self.config.active_scene_id = id;
                            self.mark_changed(true);
                        }
                        if icon_button(
                            ui,
                            Icon::Edit,
                            24.0,
                            palette::TEXT_MUTED,
                            palette::TEXT_PRIMARY,
                            "重命名当前方案",
                        )
                        .clicked()
                        {
                            self.renaming_scene = !self.renaming_scene;
                        }
                    });
                });

                if self.renaming_scene {
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.config.active_scene_mut().name)
                                .desired_width(172.0),
                        );
                        if resp.changed() {
                            self.config_save_pending = true;
                        }
                        if secondary_button(ui, "确定", Some(48.0), 26.0).clicked()
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        {
                            self.renaming_scene = false;
                            self.push_to_engine_now();
                        }
                    });
                }

                let mut switch_to: Option<String> = None;
                let mut delete_scene_id: Option<String> = None;
                let scene_count = self.config.scenes.len();
                let active_id = self.config.active_scene_id.clone();

                egui::ScrollArea::vertical()
                    .id_salt("scenes_scroll")
                    .max_height(116.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for sc in &self.config.scenes {
                            let is_active = sc.id == active_id;
                            let avail_w = ui.available_width();
                            let (row_rect, row_resp) =
                                ui.allocate_exact_size(Vec2::new(avail_w, 32.0), Sense::click());
                            let hovered = row_resp.hovered()
                                || ui.rect_contains_pointer(row_rect);

                            let bg = if is_active {
                                palette::BG_RAISED
                            } else if hovered {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 10)
                            } else {
                                Color32::TRANSPARENT
                            };
                            let p = ui.painter();
                            p.rect_filled(row_rect, CornerRadius::same(7), bg);
                            if is_active {
                                p.rect_stroke(
                                    row_rect,
                                    CornerRadius::same(7),
                                    Stroke::new(1.0_f32, palette::BORDER_STRONG),
                                    StrokeKind::Inside,
                                );
                                // 左侧克制高亮竖条
                                p.rect_filled(
                                    Rect::from_min_size(
                                        Pos2::new(row_rect.left() + 1.5, row_rect.top() + 7.0),
                                        Vec2::new(2.5, 18.0),
                                    ),
                                    CornerRadius::same(2),
                                    palette::TEXT_PRIMARY,
                                );
                            }

                            p.text(
                                Pos2::new(row_rect.left() + 12.0, row_rect.center().y),
                                Align2::LEFT_CENTER,
                                &sc.name,
                                FontId::proportional(13.0),
                                if is_active {
                                    palette::TEXT_PRIMARY
                                } else {
                                    palette::TEXT_SECONDARY
                                },
                            );

                            // 悬停时才柔和浮现删除小图标（零视觉噪音）
                            if scene_count > 1 && hovered {
                                let del_rect = Rect::from_min_size(
                                    Pos2::new(row_rect.right() - 26.0, row_rect.top() + 4.0),
                                    Vec2::splat(24.0),
                                );
                                let del_resp = ui.interact(
                                    del_rect,
                                    egui::Id::new(("del_scene", &sc.id)),
                                    Sense::click(),
                                );
                                if del_resp.hovered() {
                                    ui.painter().rect_filled(
                                        del_rect,
                                        CornerRadius::same(5),
                                        palette::BG_HOVER,
                                    );
                                }
                                paint_icon(
                                    ui.painter(),
                                    del_rect.shrink(4.0),
                                    Icon::Trash,
                                    if del_resp.hovered() {
                                        palette::DANGER
                                    } else {
                                        palette::TEXT_MUTED
                                    },
                                );
                                if del_resp.clicked() {
                                    delete_scene_id = Some(sc.id.clone());
                                }
                            } else if row_resp.clicked() && !is_active {
                                switch_to = Some(sc.id.clone());
                            }
                        }
                    });

                if let Some(id) = switch_to {
                    self.config.active_scene_id = id;
                    self.selected_item_id = None;
                    self.mark_changed(true);
                }
                if let Some(del_id) = delete_scene_id {
                    self.config.scenes.retain(|s| s.id != del_id);
                    if self.config.active_scene_id == del_id {
                        self.config.active_scene_id = self.config.scenes[0].id.clone();
                    }
                    self.selected_item_id = None;
                    self.mark_changed(true);
                }

                hairline_h(ui);

                // --- 区块 2：向假桌面摆放元素（2×3 精致暗色矢量卡片） ---
                ui.label(
                    RichText::new("添加摆件")
                        .size(12.5)
                        .strong()
                        .color(palette::TEXT_SECONDARY),
                );

                let tile_w = 110.0;
                egui::Grid::new("add_items_grid")
                    .num_columns(2)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        if tool_tile_button(ui, Icon::Folder, "假图标", tile_w).clicked() {
                            self.add_item(DesktopItem {
                                id: 0,
                                x: 0.08,
                                y: 0.08,
                                w: 0.048,
                                h: 0.095,
                                opacity: 1.0,
                                visible: true,
                                locked: false,
                                kind: ItemKind::FakeIcon {
                                    label: "新建文件夹".into(),
                                    icon: IconSource::Builtin {
                                        icon: BuiltinIcon::Folder,
                                    },
                                    text_color: [244, 247, 252],
                                },
                            });
                        }
                        if tool_tile_button(ui, Icon::AppWindow, "导入程序", tile_w)
                            .on_hover_text("从本地 .exe / .lnk / 文件夹提取真实图标")
                            .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("选择程序、快捷方式或图标文件")
                                .pick_file()
                            {
                                self.add_dropped_file(&p, 0.14, 0.18, false);
                            }
                        }
                        ui.end_row();

                        if tool_tile_button(ui, Icon::Image, "图片贴纸", tile_w).clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("选择图片或透明 PNG Logo")
                                .add_filter("图片文件", &["png", "jpg", "jpeg", "webp", "bmp"])
                                .pick_file()
                            {
                                self.add_dropped_file(&p, 0.5, 0.45, false);
                            }
                        }
                        if tool_tile_button(ui, Icon::Type, "文字便签", tile_w).clicked() {
                            self.add_item(DesktopItem {
                                id: 0,
                                x: 0.36,
                                y: 0.38,
                                w: 0.27,
                                h: 0.17,
                                opacity: 1.0,
                                visible: true,
                                locked: false,
                                kind: ItemKind::TextCard {
                                    title: "自定义便签".into(),
                                    body: "在右侧编辑内容，支持卡片底板或纯文字透明水印。".into(),
                                    text_color: [244, 247, 252],
                                    bg_color: [18, 22, 30, 215],
                                    font_size: 22.0,
                                    corner_radius: 14.0,
                                    show_background: true,
                                },
                            });
                        }
                        ui.end_row();

                        if tool_tile_button(ui, Icon::Clock, "实时时钟", tile_w).clicked() {
                            self.add_item(DesktopItem {
                                id: 0,
                                x: 0.78,
                                y: 0.05,
                                w: 0.18,
                                h: 0.13,
                                opacity: 1.0,
                                visible: true,
                                locked: false,
                                kind: ItemKind::ClockWidget {
                                    text_color: [244, 247, 252],
                                    bg_color: [16, 20, 28, 180],
                                    show_seconds: false,
                                    show_date: true,
                                    show_background: true,
                                },
                            });
                        }
                        if tool_tile_button(ui, Icon::Layout, "分区底板", tile_w).clicked() {
                            self.add_item(DesktopItem {
                                id: 0,
                                x: 0.03,
                                y: 0.05,
                                w: 0.22,
                                h: 0.38,
                                opacity: 1.0,
                                visible: true,
                                locked: false,
                                kind: ItemKind::ZonePanel {
                                    title: "工作区".into(),
                                    bg_color: [16, 20, 28, 150],
                                    border_color: [148, 163, 184, 75],
                                    title_color: [226, 232, 240],
                                    corner_radius: 14.0,
                                },
                            });
                        }
                        ui.end_row();
                    });

                hairline_h(ui);

                // --- 区块 3：已摆放图层（悬停浮现操作，安静干净） ---
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("画布图层")
                            .size(12.5)
                            .strong()
                            .color(palette::TEXT_SECONDARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cnt = self.config.active_scene().items.len();
                        ui.label(
                            RichText::new(format!("{cnt}"))
                                .size(11.5)
                                .monospace()
                                .color(palette::TEXT_MUTED),
                        );
                    });
                });

                let mut select_id: Option<u64> = None;
                let mut toggle_vis: Option<u64> = None;
                let mut move_req: Option<(u64, i32)> = None;
                let mut del_id: Option<u64> = None;

                let items_snapshot: Vec<(u64, Icon, String, bool, bool)> = self
                    .config
                    .active_scene()
                    .items
                    .iter()
                    .rev()
                    .map(|it| (it.id, item_kind_icon(&it.kind), clean_item_title(it), it.visible, it.locked))
                    .collect();

                if items_snapshot.is_empty() {
                    ui.add_space(16.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("纯净壁纸状态")
                                .size(12.5)
                                .color(palette::TEXT_SECONDARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("点击上方添加摆件，或直接把图片/程序拖进画布")
                                .size(11.5)
                                .color(palette::TEXT_MUTED),
                        );
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("layers_scroll")
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            for (id, kind_ic, name, visible, locked) in items_snapshot {
                                let selected = self.selected_item_id == Some(id);
                                let avail_w = ui.available_width();
                                let (row_rect, row_resp) = ui.allocate_exact_size(
                                    Vec2::new(avail_w, 34.0),
                                    Sense::click(),
                                );
                                let hovered = row_resp.hovered()
                                    || ui.rect_contains_pointer(row_rect);

                                let bg = if selected {
                                    palette::BG_RAISED
                                } else if hovered {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 10)
                                } else {
                                    Color32::TRANSPARENT
                                };
                                let p = ui.painter();
                                p.rect_filled(row_rect, CornerRadius::same(7), bg);
                                if selected {
                                    p.rect_stroke(
                                        row_rect,
                                        CornerRadius::same(7),
                                        Stroke::new(1.0_f32, palette::ACCENT),
                                        StrokeKind::Inside,
                                    );
                                }

                                // 左侧类型矢量图标
                                let ic_rect = Rect::from_min_size(
                                    Pos2::new(row_rect.left() + 8.0, row_rect.center().y - 7.5),
                                    Vec2::splat(15.0),
                                );
                                paint_icon(
                                    p,
                                    ic_rect,
                                    kind_ic,
                                    if !visible {
                                        palette::TEXT_MUTED
                                    } else if selected {
                                        palette::TEXT_PRIMARY
                                    } else {
                                        palette::TEXT_SECONDARY
                                    },
                                );

                                // 右侧操作区仅在悬停或选中时浮现，平时清爽留白
                                let show_actions = hovered || selected;
                                let text_right_margin = if show_actions { 96.0 } else { 22.0 };
                                let max_chars = ((avail_w - 30.0 - text_right_margin) / 11.5)
                                    .max(4.0) as usize;
                                let display_name: String = if name.chars().count() > max_chars {
                                    format!(
                                        "{}…",
                                        name.chars().take(max_chars.saturating_sub(1)).collect::<String>()
                                    )
                                } else {
                                    name
                                };
                                p.text(
                                    Pos2::new(ic_rect.right() + 8.0, row_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    display_name,
                                    FontId::proportional(12.5),
                                    if visible {
                                        palette::TEXT_PRIMARY
                                    } else {
                                        palette::TEXT_MUTED
                                    },
                                );

                                if locked && !show_actions {
                                    let lr = Rect::from_min_size(
                                        Pos2::new(row_rect.right() - 22.0, row_rect.center().y - 6.0),
                                        Vec2::splat(12.0),
                                    );
                                    paint_icon(p, lr, Icon::Lock, palette::TEXT_MUTED);
                                }

                                if show_actions {
                                    let btn_sz = 22.0;
                                    let cy = row_rect.center().y - btn_sz * 0.5;
                                    let actions = [
                                        (0, if visible { Icon::Eye } else { Icon::EyeOff }, "显示/隐藏", palette::TEXT_SECONDARY),
                                        (1, Icon::ArrowUp, "上移图层", palette::TEXT_SECONDARY),
                                        (2, Icon::ArrowDown, "下移图层", palette::TEXT_SECONDARY),
                                        (3, Icon::Trash, "删除图层", palette::DANGER),
                                    ];
                                    let mut clicked_action = false;
                                    for (idx, a_ic, tip, hover_col) in actions {
                                        let bx = row_rect.right() - 6.0 - (4 - idx) as f32 * (btn_sz + 1.0);
                                        let br = Rect::from_min_size(Pos2::new(bx, cy), Vec2::splat(btn_sz));
                                        let bresp = ui
                                            .interact(br, egui::Id::new(("layer_act", id, idx)), Sense::click())
                                            .on_hover_text(tip);
                                        if bresp.hovered() {
                                            ui.painter().rect_filled(br, CornerRadius::same(5), palette::BG_HOVER);
                                        }
                                        paint_icon(
                                            ui.painter(),
                                            br.shrink(3.5),
                                            a_ic,
                                            if bresp.hovered() {
                                                hover_col
                                            } else if idx == 0 && !visible {
                                                palette::TEXT_MUTED
                                            } else {
                                                palette::TEXT_MUTED
                                            },
                                        );
                                        if bresp.clicked() {
                                            clicked_action = true;
                                            match idx {
                                                0 => toggle_vis = Some(id),
                                                1 => move_req = Some((id, 1)),
                                                2 => move_req = Some((id, -1)),
                                                3 => del_id = Some(id),
                                                _ => {}
                                            }
                                        }
                                    }
                                    if !clicked_action && row_resp.clicked() {
                                        select_id = Some(id);
                                    }
                                } else if row_resp.clicked() {
                                    select_id = Some(id);
                                }
                            }
                        });
                }

                if let Some(id) = select_id {
                    self.selected_item_id = Some(id);
                }
                if let Some(id) = toggle_vis {
                    if let Some(it) = self
                        .config
                        .active_scene_mut()
                        .items
                        .iter_mut()
                        .find(|i| i.id == id)
                    {
                        it.visible = !it.visible;
                    }
                    self.mark_changed(true);
                }
                if let Some((id, d)) = move_req {
                    self.move_item_layer(id, d);
                }
                if let Some(id) = del_id {
                    if self.selected_item_id == Some(id) {
                        self.selected_item_id = None;
                    }
                    self.config
                        .active_scene_mut()
                        .items
                        .retain(|i| i.id != id);
                    self.mark_changed(true);
                }
            });
    }

    // =========================================================================
    // 右侧栏：296px 卡片分组属性检视器
    // =========================================================================
    fn draw_right_inspector(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("right_panel")
            .exact_width(296.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(palette::BG_PANEL)
                    .inner_margin(Margin::same(14))
                    .stroke(Stroke::new(1.0_f32, palette::BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    if let Some(sel_id) = self.selected_item_id {
                        let exists = self
                            .config
                            .active_scene()
                            .items
                            .iter()
                            .any(|it| it.id == sel_id);
                        if exists {
                            self.draw_item_inspector(ui, sel_id);
                            return;
                        } else {
                            self.selected_item_id = None;
                        }
                    }
                    self.draw_background_inspector(ui);
                });
            });
    }

    fn draw_background_inspector(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("壁纸与背景")
                    .size(14.0)
                    .strong()
                    .color(palette::TEXT_PRIMARY),
            );
        });
        ui.label(
            RichText::new("点选画布中的摆件可编辑其属性，点击空白处返回此处。")
                .size(11.5)
                .color(palette::TEXT_MUTED),
        );

        let cur_kind = match self.config.active_scene().background {
            BackgroundConfig::Solid { .. } => 0,
            BackgroundConfig::Gradient { .. } => 1,
            BackgroundConfig::Image { .. } => 2,
        };
        let mut new_kind = cur_kind;
        if segmented_control(
            ui,
            &mut new_kind,
            &[
                (1, "质感渐变", "双色平滑渐变壁纸"),
                (2, "本地图片", "自定义壁纸图片，支持虚化与压暗"),
                (0, "纯色", "极简纯色桌面"),
            ],
            32.0,
        ) {
            self.config.active_scene_mut().background = match new_kind {
                0 => BackgroundConfig::Solid {
                    color: [18, 22, 30],
                },
                1 => BackgroundConfig::Gradient {
                    top_left: [18, 32, 54],
                    bottom_right: [10, 15, 28],
                    subtle_grid: false,
                },
                _ => BackgroundConfig::Image {
                    path: String::new(),
                    fit: WallpaperFit::Cover,
                    darken: 0.0,
                    blur: 0.0,
                },
            };
            self.mark_changed(true);
        }

        let mut changed = false;

        match &mut self.config.active_scene_mut().background {
            BackgroundConfig::Solid { color } => {
                inspector_card(ui, "颜色设置", |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("背景色").size(12.5).color(palette::TEXT_SECONDARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= color_rgb_picker(ui, color);
                        });
                    });
                    ui.add_space(10.0);
                    ui.label(RichText::new("预设纯色").size(11.5).color(palette::TEXT_MUTED));
                    ui.add_space(6.0);
                    let solids: [(&str, [u8; 3]); 6] = [
                        ("石墨黑", [16, 17, 20]),
                        ("深海蓝", [16, 26, 44]),
                        ("冷松青", [16, 34, 38]),
                        ("深岩灰", [28, 31, 38]),
                        ("暖炭灰", [32, 29, 27]),
                        ("极简浅灰", [235, 238, 244]),
                    ];
                    egui::Grid::new("solid_swatches")
                        .num_columns(2)
                        .spacing([6.0, 6.0])
                        .show(ui, |ui| {
                            for (i, (name, c)) in solids.iter().enumerate() {
                                if gradient_swatch_card(ui, name, *c, *c, *color == *c, 118.0).clicked() {
                                    *color = *c;
                                    changed = true;
                                }
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                });
            }
            BackgroundConfig::Gradient {
                top_left,
                bottom_right,
                subtle_grid,
            } => {
                inspector_card(ui, "配色方案", |ui| {
                    let palettes: [(&str, [u8; 3], [u8; 3]); 6] = [
                        ("深海静谧", [18, 32, 54], [10, 15, 28]),
                        ("曜石石墨", [24, 26, 32], [12, 13, 16]),
                        ("深林松翠", [16, 40, 44], [10, 20, 24]),
                        ("极地靛青", [22, 42, 68], [14, 24, 42]),
                        ("暖岩暮灰", [46, 38, 34], [22, 20, 22]),
                        ("晴空浅雾", [214, 228, 245], [238, 242, 248]),
                    ];
                    egui::Grid::new("grad_presets")
                        .num_columns(2)
                        .spacing([6.0, 6.0])
                        .show(ui, |ui| {
                            for (i, (name, c1, c2)) in palettes.iter().enumerate() {
                                let sel = *top_left == *c1 && *bottom_right == *c2;
                                if gradient_swatch_card(ui, name, *c1, *c2, sel, 118.0).clicked() {
                                    *top_left = *c1;
                                    *bottom_right = *c2;
                                    changed = true;
                                }
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                });

                inspector_card(ui, "自定义微调", |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("左上色").size(12.5).color(palette::TEXT_SECONDARY));
                        changed |= color_rgb_picker(ui, top_left);
                        ui.add_space(12.0);
                        ui.label(RichText::new("右下色").size(12.5).color(palette::TEXT_SECONDARY));
                        changed |= color_rgb_picker(ui, bottom_right);
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("叠加精致暗纹网格")
                                .size(12.5)
                                .color(palette::TEXT_SECONDARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= toggle_switch(ui, subtle_grid, palette::ACCENT).changed();
                        });
                    });
                });
            }
            BackgroundConfig::Image {
                path,
                fit,
                darken,
                blur,
            } => {
                inspector_card(ui, "壁纸文件", |ui| {
                    if secondary_button(ui, "选择本地图片壁纸...", Some(242.0), 32.0).clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_title("选择假桌面壁纸图片")
                            .add_filter("图片", &["png", "jpg", "jpeg", "webp", "bmp"])
                            .pick_file()
                        {
                            *path = p.to_string_lossy().to_string();
                            changed = true;
                        }
                    }
                    if !path.is_empty() {
                        ui.add_space(6.0);
                        let fname = Path::new(path.as_str())
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(path.as_str());
                        ui.label(
                            RichText::new(fname)
                                .size(11.5)
                                .color(palette::TEXT_SECONDARY),
                        )
                        .on_hover_text(path.as_str());
                    }
                    ui.add_space(8.0);
                    changed |= segmented_control(
                        ui,
                        fit,
                        &[
                            (WallpaperFit::Cover, "铺满裁剪", ""),
                            (WallpaperFit::Contain, "完整适应", ""),
                            (WallpaperFit::Stretch, "拉伸", ""),
                        ],
                        28.0,
                    );
                });

                inspector_card(ui, "氛围调节", |ui| {
                    changed |= custom_slider(ui, "画面压暗", darken, 0.0..=0.75, |v| {
                        format!("{}%", (v * 100.0).round() as i32)
                    });
                    ui.add_space(6.0);
                    changed |= custom_slider(ui, "背景虚化", blur, 0.0..=12.0, |v| {
                        format!("{v:.1}px")
                    });
                });
            }
        }

        if changed {
            self.mark_changed(true);
        }
    }

    fn draw_item_inspector(&mut self, ui: &mut Ui, sel_id: u64) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("摆件属性")
                    .size(14.0)
                    .strong()
                    .color(palette::TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, "返回背景", Some(72.0), 26.0).clicked() {
                    self.selected_item_id = None;
                }
            });
        });

        let mut changed = false;
        let mut req_delete = false;
        let mut req_dup = false;
        let mut req_layer: Option<i32> = None;

        if let Some(item) = self
            .config
            .active_scene_mut()
            .items
            .iter_mut()
            .find(|it| it.id == sel_id)
        {
            // 卡片 1：快捷操作与显隐锁定
            inspector_card(ui, "操作与状态", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if icon_button(ui, Icon::Copy, 28.0, palette::TEXT_SECONDARY, palette::TEXT_PRIMARY, "复制摆件 (Ctrl+D)").clicked() {
                        req_dup = true;
                    }
                    if icon_button(ui, Icon::ArrowUp, 28.0, palette::TEXT_SECONDARY, palette::TEXT_PRIMARY, "上移一层").clicked() {
                        req_layer = Some(1);
                    }
                    if icon_button(ui, Icon::ArrowDown, 28.0, palette::TEXT_SECONDARY, palette::TEXT_PRIMARY, "下移一层").clicked() {
                        req_layer = Some(-1);
                    }
                    if icon_button(
                        ui,
                        if item.visible { Icon::Eye } else { Icon::EyeOff },
                        28.0,
                        if item.visible { palette::TEXT_PRIMARY } else { palette::TEXT_MUTED },
                        palette::TEXT_PRIMARY,
                        "显示或隐藏",
                    )
                    .clicked()
                    {
                        item.visible = !item.visible;
                        changed = true;
                    }
                    if icon_button(
                        ui,
                        if item.locked { Icon::Lock } else { Icon::Unlock },
                        28.0,
                        if item.locked { palette::ACCENT } else { palette::TEXT_SECONDARY },
                        palette::TEXT_PRIMARY,
                        "锁定或解锁位置",
                    )
                    .clicked()
                    {
                        item.locked = !item.locked;
                        changed = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(
                            ui,
                            Icon::Trash,
                            28.0,
                            palette::TEXT_MUTED,
                            palette::DANGER,
                            "删除摆件 (Delete)",
                        )
                        .clicked()
                        {
                            req_delete = true;
                        }
                    });
                });

                ui.add_space(10.0);
                changed |= custom_slider(ui, "不透明度", &mut item.opacity, 0.1..=1.0, |v| {
                    format!("{}%", (v * 100.0).round() as i32)
                });
            });

            // 卡片 2：类型专属内容与样式
            match &mut item.kind {
                ItemKind::FakeIcon {
                    label,
                    icon,
                    text_color,
                } => {
                    inspector_card(ui, "图标内容", |ui| {
                        ui.label(RichText::new("显示名称").size(12.0).color(palette::TEXT_SECONDARY));
                        ui.add_space(4.0);
                        changed |= ui
                            .add(egui::TextEdit::singleline(label).desired_width(240.0))
                            .changed();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("文字颜色").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgb_picker(ui, text_color);
                            });
                        });
                    });

                    inspector_card(ui, "图标样式", |ui| {
                        egui::Grid::new("builtin_icons_grid")
                            .num_columns(2)
                            .spacing([6.0, 6.0])
                            .show(ui, |ui| {
                                for (i, bi) in BuiltinIcon::ALL.iter().enumerate() {
                                    let is_sel = matches!(icon, IconSource::Builtin { icon: cur } if cur == bi);
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(118.0, 28.0), Sense::click());
                                    let bg = if is_sel {
                                        palette::BG_ACTIVE
                                    } else if resp.hovered() {
                                        palette::BG_HOVER
                                    } else {
                                        palette::BG_RAISED
                                    };
                                    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                                    if is_sel {
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(6),
                                            Stroke::new(1.0_f32, palette::ACCENT),
                                            StrokeKind::Inside,
                                        );
                                    }
                                    ui.painter().text(
                                        rect.center(),
                                        Align2::CENTER_CENTER,
                                        bi.label_zh(),
                                        FontId::proportional(12.0),
                                        if is_sel { palette::TEXT_PRIMARY } else { palette::TEXT_SECONDARY },
                                    );
                                    if resp.clicked() {
                                        *icon = IconSource::Builtin { icon: *bi };
                                        changed = true;
                                    }
                                    if i % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                        ui.add_space(8.0);
                        if secondary_button(ui, "从 .exe / .lnk / 图片提取...", Some(242.0), 30.0)
                            .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("选择程序、快捷方式或图片")
                                .pick_file()
                            {
                                let ps = p.to_string_lossy().to_string();
                                if let Some((_, _, _, name)) = extract_file_icon_rgba(&ps) {
                                    if label.trim().is_empty() || label == "新建文件夹" {
                                        *label = name;
                                    }
                                }
                                *icon = IconSource::FilePath { path: ps };
                                changed = true;
                            }
                        }
                    });
                }

                ItemKind::ImageSticker {
                    path,
                    corner_radius,
                    shadow,
                } => {
                    inspector_card(ui, "贴图外观", |ui| {
                        if secondary_button(ui, "更换图片 / Logo...", Some(242.0), 30.0).clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("选择贴图文件")
                                .add_filter("图片", &["png", "jpg", "jpeg", "webp", "bmp"])
                                .pick_file()
                            {
                                *path = p.to_string_lossy().to_string();
                                changed = true;
                            }
                        }
                        if !path.is_empty() {
                            ui.add_space(4.0);
                            let fname = Path::new(path.as_str())
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(path.as_str());
                            ui.label(RichText::new(fname).size(11.5).color(palette::TEXT_MUTED));
                        }
                        ui.add_space(8.0);
                        changed |= custom_slider(ui, "圆角半径", corner_radius, 0.0..=64.0, |v| {
                            format!("{:.0}px", v)
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("柔和投影").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, shadow, palette::ACCENT).changed();
                            });
                        });
                    });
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
                    inspector_card(ui, "文本内容", |ui| {
                        ui.label(RichText::new("标题（留空则仅显示正文）").size(11.5).color(palette::TEXT_MUTED));
                        ui.add_space(4.0);
                        changed |= ui
                            .add(egui::TextEdit::singleline(title).desired_width(240.0))
                            .changed();
                        ui.add_space(8.0);
                        ui.label(RichText::new("正文内容").size(11.5).color(palette::TEXT_MUTED));
                        ui.add_space(4.0);
                        changed |= ui
                            .add(
                                egui::TextEdit::multiline(body)
                                    .desired_rows(4)
                                    .desired_width(240.0),
                            )
                            .changed();
                    });

                    inspector_card(ui, "排版与底板", |ui| {
                        changed |= custom_slider(ui, "字号", font_size, 12.0..=56.0, |v| {
                            format!("{:.0}px", v)
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("文字颜色").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgb_picker(ui, text_color);
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("卡片底板").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, show_background, palette::ACCENT).changed();
                            });
                        });
                        if *show_background {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("底板色与透明度").size(12.0).color(palette::TEXT_SECONDARY));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    changed |= color_rgba_picker(ui, bg_color);
                                });
                            });
                            ui.add_space(6.0);
                            changed |= custom_slider(ui, "卡片圆角", corner_radius, 0.0..=36.0, |v| {
                                format!("{:.0}px", v)
                            });
                        }
                    });
                }

                ItemKind::ClockWidget {
                    text_color,
                    bg_color,
                    show_seconds,
                    show_date,
                    show_background,
                } => {
                    inspector_card(ui, "时钟样式", |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("显示秒数").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, show_seconds, palette::ACCENT).changed();
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("显示日期与星期").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, show_date, palette::ACCENT).changed();
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("卡片底板").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, show_background, palette::ACCENT).changed();
                            });
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("文字颜色").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgb_picker(ui, text_color);
                            });
                        });
                        if *show_background {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("底板颜色").size(12.0).color(palette::TEXT_SECONDARY));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    changed |= color_rgba_picker(ui, bg_color);
                                });
                            });
                        }
                    });
                }

                ItemKind::ZonePanel {
                    title,
                    bg_color,
                    border_color,
                    title_color,
                    corner_radius,
                } => {
                    inspector_card(ui, "分区设置", |ui| {
                        ui.label(RichText::new("分区标题").size(11.5).color(palette::TEXT_MUTED));
                        ui.add_space(4.0);
                        changed |= ui
                            .add(egui::TextEdit::singleline(title).desired_width(240.0))
                            .changed();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("标题色").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgb_picker(ui, title_color);
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("底板色").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgba_picker(ui, bg_color);
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("边框色").size(12.0).color(palette::TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgba_picker(ui, border_color);
                            });
                        });
                        ui.add_space(6.0);
                        changed |= custom_slider(ui, "分区圆角", corner_radius, 0.0..=32.0, |v| {
                            format!("{:.0}px", v)
                        });
                    });
                }
            }

            // 卡片 3：精确位置与尺寸（紧凑 2×2 布局）
            inspector_card(ui, "位置与尺寸", |ui| {
                let mut x_pct = item.x * 100.0;
                let mut y_pct = item.y * 100.0;
                let mut w_pct = item.w * 100.0;
                let mut h_pct = item.h * 100.0;
                if custom_slider(ui, "水平位置 X", &mut x_pct, 0.0..=98.0, |v| format!("{v:.1}%")) {
                    item.x = x_pct / 100.0;
                    changed = true;
                }
                if custom_slider(ui, "垂直位置 Y", &mut y_pct, 0.0..=98.0, |v| format!("{v:.1}%")) {
                    item.y = y_pct / 100.0;
                    changed = true;
                }
                if custom_slider(ui, "宽度 W", &mut w_pct, 2.0..=100.0, |v| format!("{v:.1}%")) {
                    item.w = w_pct / 100.0;
                    changed = true;
                }
                if custom_slider(ui, "高度 H", &mut h_pct, 3.0..=100.0, |v| format!("{v:.1}%")) {
                    item.h = h_pct / 100.0;
                    changed = true;
                }
            });
        }

        if changed {
            self.mark_changed(true);
        }
        if req_delete {
            self.delete_selected_item();
        }
        if req_dup {
            self.duplicate_selected_item();
        }
        if let Some(d) = req_layer {
            self.move_item_layer(sel_id, d);
        }
    }

    // =========================================================================
    // 中央工作台：核心“主角”实时录屏监视画布（含中心磁吸线与点阵底板）
    // =========================================================================
    fn draw_center_canvas(&mut self, ctx: &egui::Context, monitors: &[MonitorInfo]) {
        let active_mon = self.current_monitor(monitors).cloned();
        let aspect = active_mon
            .as_ref()
            .map(|m| m.width as f32 / m.height.max(1) as f32)
            .unwrap_or(16.0 / 9.0);

        self.refresh_preview_texture(ctx, aspect);

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette::BG_CANVAS)
                    .inner_margin(Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| {
                // 画布元信息栏（安静退后）
                ui.horizontal(|ui| {
                    let res_str = active_mon
                        .as_ref()
                        .map(|m| format!("{} × {}", m.width, m.height))
                        .unwrap_or_else(|| "1920 × 1080".into());
                    ui.label(
                        RichText::new("录屏输出监视画布")
                            .size(13.0)
                            .strong()
                            .color(palette::TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new(res_str)
                            .size(12.0)
                            .monospace()
                            .color(palette::TEXT_MUTED),
                    );

                    if monitors.len() > 1 {
                        top_divider(ui);
                        egui::ComboBox::from_id_salt("monitor_picker")
                            .selected_text(
                                active_mon
                                    .as_ref()
                                    .map(|m| m.display_label.as_str())
                                    .unwrap_or("主显示器"),
                            )
                            .show_ui(ui, |ui| {
                                for (idx, m) in monitors.iter().enumerate() {
                                    ui.selectable_value(
                                        &mut self.selected_monitor_idx,
                                        idx,
                                        &m.display_label,
                                    );
                                }
                            });
                        if let Some(mon) = &active_mon {
                            let all_enabled = self.config.enabled_monitors.is_empty();
                            let mut mon_on = all_enabled
                                || self.config.enabled_monitors.contains(&mon.device_name);
                            if toggle_switch(ui, &mut mon_on, palette::POSITIVE).changed() {
                                if all_enabled {
                                    self.config.enabled_monitors =
                                        monitors.iter().map(|m| m.device_name.clone()).collect();
                                }
                                if mon_on {
                                    if !self.config.enabled_monitors.contains(&mon.device_name) {
                                        self.config.enabled_monitors.push(mon.device_name.clone());
                                    }
                                } else {
                                    self.config
                                        .enabled_monitors
                                        .retain(|d| d != &mon.device_name);
                                }
                                self.mark_changed(true);
                            }
                            ui.label(RichText::new("护航此屏").size(12.0).color(palette::TEXT_SECONDARY));
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if toggle_switch(ui, &mut self.config.snap_to_grid, palette::ACCENT)
                            .changed()
                        {
                            self.config_save_pending = true;
                        }
                        ui.label(
                            RichText::new("网格对齐")
                                .size(12.0)
                                .color(palette::TEXT_SECONDARY),
                        );
                        top_divider(ui);
                        ui.label(
                            RichText::new("拖入图片或 .exe 至画布可直接摆放")
                                .size(11.5)
                                .color(palette::TEXT_MUTED),
                        );
                    });
                });

                ui.add_space(12.0);

                // 工作台画布容器（带精致微妙点阵纹理）
                let avail = ui.available_size();
                let bottom_reserve = 28.0;
                let work_h = (avail.y - bottom_reserve).max(180.0);
                let (work_rect, _) =
                    ui.allocate_exact_size(Vec2::new(avail.x, work_h), Sense::hover());

                let painter = ui.painter();
                // 绘制克制的工作台点阵背景
                draw_canvas_dot_grid(painter, work_rect);

                // 计算居中的监视器画面
                let pad_x = 18.0;
                let pad_y = 14.0;
                let max_w = (work_rect.width() - pad_x * 2.0).max(200.0);
                let max_h = (work_rect.height() - pad_y * 2.0).max(140.0);
                let (cw, ch) = if max_w / max_h > aspect {
                    (max_h * aspect, max_h)
                } else {
                    (max_w, max_w / aspect)
                };
                let canvas_rect = Rect::from_center_size(work_rect.center(), Vec2::new(cw, ch));

                // 物理监视器暗框 + 柔和底影
                painter.rect_filled(
                    canvas_rect.expand(6.0).translate(Vec2::new(0.0, 6.0)),
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(0, 0, 0, 110),
                );
                painter.rect_filled(
                    canvas_rect.expand(4.0),
                    CornerRadius::same(10),
                    Color32::from_rgb(24, 24, 28),
                );
                painter.rect_stroke(
                    canvas_rect.expand(4.0),
                    CornerRadius::same(10),
                    Stroke::new(1.0_f32, palette::BORDER_STRONG),
                    StrokeKind::Inside,
                );

                if let Some(tex) = &self.preview_tex {
                    painter.image(
                        tex.id(),
                        canvas_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                // 任务栏安全区提示（支持任意停靠方向）
                if let Some(mon) = &active_mon {
                    draw_taskbar_guide(painter, canvas_rect, mon);
                }

                // 交互层：点选、拖拽移动、中心磁吸、缩放
                let resp = ui.interact(
                    canvas_rect,
                    egui::Id::new("fake_desktop_canvas_interact"),
                    Sense::click_and_drag(),
                );
                let handle_sz = 10.0;
                let pointer_pos = ctx.input(|i| i.pointer.interact_pos());

                // 绘制中心对齐辅助线（拖动磁吸时亮起）
                if let Some(gx) = self.snap_guide_x {
                    let sx = canvas_rect.left() + gx * canvas_rect.width();
                    painter.line_segment(
                        [Pos2::new(sx, canvas_rect.top()), Pos2::new(sx, canvas_rect.bottom())],
                        Stroke::new(1.0_f32, palette::ACCENT),
                    );
                }
                if let Some(gy) = self.snap_guide_y {
                    let sy = canvas_rect.top() + gy * canvas_rect.height();
                    painter.line_segment(
                        [Pos2::new(canvas_rect.left(), sy), Pos2::new(canvas_rect.right(), sy)],
                        Stroke::new(1.0_f32, palette::ACCENT),
                    );
                }

                // 绘制悬停与选中框
                for item in &self.config.active_scene().items {
                    if !item.visible {
                        continue;
                    }
                    let r = item_screen_rect(canvas_rect, item);
                    let is_sel = self.selected_item_id == Some(item.id);
                    if is_sel {
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(4),
                            Stroke::new(1.5_f32, palette::ACCENT),
                            StrokeKind::Outside,
                        );
                        // 选中元素右上角简洁尺寸气泡（仅拖动时显示）
                        if self.drag_mode.is_some() {
                            let tag = format!(
                                "{:.0}%, {:.0}%",
                                item.x * 100.0,
                                item.y * 100.0
                            );
                            let tag_rect = Rect::from_min_size(
                                Pos2::new(r.left(), (r.top() - 20.0).max(canvas_rect.top() + 2.0)),
                                Vec2::new(72.0, 17.0),
                            );
                            painter.rect_filled(tag_rect, CornerRadius::same(4), palette::ACCENT);
                            painter.text(
                                tag_rect.center(),
                                Align2::CENTER_CENTER,
                                tag,
                                FontId::monospace(10.0),
                                Color32::WHITE,
                            );
                        }
                        if !item.locked {
                            let center = Pos2::new(r.right(), r.bottom());
                            painter.circle_filled(center, 5.0, Color32::WHITE);
                            painter.circle_stroke(center, 5.0, Stroke::new(1.8_f32, palette::ACCENT));
                        }
                    } else if let Some(p) = pointer_pos {
                        if r.contains(p) && self.drag_mode.is_none() {
                            painter.rect_stroke(
                                r,
                                CornerRadius::same(4),
                                Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(147, 197, 253, 140),
                                ),
                                StrokeKind::Outside,
                            );
                        }
                    }
                }

                // 鼠标按下命中测试
                if resp.drag_started() || resp.clicked() {
                    if let Some(p) = pointer_pos {
                        let norm_x = (p.x - canvas_rect.left()) / canvas_rect.width();
                        let norm_y = (p.y - canvas_rect.top()) / canvas_rect.height();

                        let mut hit_resize = None;
                        if let Some(sel_id) = self.selected_item_id {
                            if let Some(it) = self
                                .config
                                .active_scene()
                                .items
                                .iter()
                                .find(|i| i.id == sel_id && i.visible && !i.locked)
                            {
                                let r = item_screen_rect(canvas_rect, it);
                                let h_rect = Rect::from_center_size(
                                    Pos2::new(r.right(), r.bottom()),
                                    Vec2::splat(handle_sz + 8.0),
                                );
                                if h_rect.contains(p) {
                                    hit_resize = Some((it.id, it.w, it.h));
                                }
                            }
                        }

                        if let Some((id, orig_w, orig_h)) = hit_resize {
                            self.drag_mode = Some(DragMode::Resize {
                                item_id: id,
                                start_x: norm_x,
                                start_y: norm_y,
                                orig_w,
                                orig_h,
                            });
                        } else {
                            let hit = self
                                .config
                                .active_scene()
                                .items
                                .iter()
                                .rev()
                                .find(|it| it.visible && item_screen_rect(canvas_rect, it).contains(p))
                                .map(|it| (it.id, it.x, it.y, it.locked));
                            if let Some((id, ix, iy, locked)) = hit {
                                self.selected_item_id = Some(id);
                                if resp.drag_started() && !locked {
                                    self.drag_mode = Some(DragMode::Move {
                                        item_id: id,
                                        offset_x: norm_x - ix,
                                        offset_y: norm_y - iy,
                                    });
                                }
                            } else {
                                self.selected_item_id = None;
                                self.drag_mode = None;
                            }
                        }
                    }
                }

                // 拖动中更新坐标（支持中心对齐磁吸 + 网格吸附）
                if resp.dragged() {
                    self.snap_guide_x = None;
                    self.snap_guide_y = None;
                    if let (Some(mode), Some(p)) = (self.drag_mode, pointer_pos) {
                        let norm_x = (p.x - canvas_rect.left()) / canvas_rect.width();
                        let norm_y = (p.y - canvas_rect.top()) / canvas_rect.height();
                        let alt_down = ctx.input(|i| i.modifiers.alt);
                        let snap = self.config.snap_to_grid && !alt_down;

                        match mode {
                            DragMode::Move {
                                item_id,
                                offset_x,
                                offset_y,
                            } => {
                                if let Some(it) = self
                                    .config
                                    .active_scene_mut()
                                    .items
                                    .iter_mut()
                                    .find(|i| i.id == item_id)
                                {
                                    let mut nx = (norm_x - offset_x).clamp(0.0, (1.0 - it.w).max(0.0));
                                    let mut ny = (norm_y - offset_y).clamp(0.0, (1.0 - it.h).max(0.0));
                                    if snap {
                                        nx = (nx * 100.0).round() / 100.0;
                                        ny = (ny * 100.0).round() / 100.0;
                                    }
                                    // 中心磁吸
                                    if !alt_down && ((nx + it.w * 0.5) - 0.5).abs() < 0.012 {
                                        nx = (0.5 - it.w * 0.5).clamp(0.0, 1.0 - it.w);
                                        self.snap_guide_x = Some(0.5);
                                    }
                                    if !alt_down && ((ny + it.h * 0.5) - 0.5).abs() < 0.014 {
                                        ny = (0.5 - it.h * 0.5).clamp(0.0, 1.0 - it.h);
                                        self.snap_guide_y = Some(0.5);
                                    }
                                    if (it.x - nx).abs() > 0.0001 || (it.y - ny).abs() > 0.0001 {
                                        it.x = nx;
                                        it.y = ny;
                                        self.mark_changed(false);
                                    }
                                }
                            }
                            DragMode::Resize {
                                item_id,
                                start_x,
                                start_y,
                                orig_w,
                                orig_h,
                            } => {
                                if let Some(it) = self
                                    .config
                                    .active_scene_mut()
                                    .items
                                    .iter_mut()
                                    .find(|i| i.id == item_id)
                                {
                                    let mut nw = (orig_w + (norm_x - start_x))
                                        .clamp(0.03, (1.0 - it.x).max(0.03));
                                    let mut nh = (orig_h + (norm_y - start_y))
                                        .clamp(0.04, (1.0 - it.y).max(0.04));
                                    if snap {
                                        nw = (nw * 100.0).round() / 100.0;
                                        nh = (nh * 100.0).round() / 100.0;
                                    }
                                    if (it.w - nw).abs() > 0.0001 || (it.h - nh).abs() > 0.0001 {
                                        it.w = nw;
                                        it.h = nh;
                                        self.mark_changed(false);
                                    }
                                }
                            }
                        }
                    }
                }

                if resp.drag_stopped() && self.drag_mode.is_some() {
                    self.drag_mode = None;
                    self.snap_guide_x = None;
                    self.snap_guide_y = None;
                    self.push_to_engine_now();
                }

                // 外部文件拖入
                let dropped = ctx.input(|i| i.raw.dropped_files.clone());
                let shift_down = ctx.input(|i| i.modifiers.shift);
                if !dropped.is_empty() {
                    let drop_pos = pointer_pos
                        .map(|p| {
                            (
                                ((p.x - canvas_rect.left()) / canvas_rect.width()).clamp(0.05, 0.92),
                                ((p.y - canvas_rect.top()) / canvas_rect.height()).clamp(0.05, 0.88),
                            )
                        })
                        .unwrap_or((0.5, 0.45));
                    for (idx, f) in dropped.iter().enumerate() {
                        if let Some(path) = &f.path {
                            let ox = (drop_pos.0 + idx as f32 * 0.04).min(0.9);
                            let oy = (drop_pos.1 + idx as f32 * 0.04).min(0.85);
                            self.add_dropped_file(path, ox, oy, shift_down);
                        }
                    }
                }

                if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
                    painter.rect_filled(
                        canvas_rect,
                        CornerRadius::same(6),
                        Color32::from_rgba_unmultiplied(15, 23, 42, 165),
                    );
                    painter.rect_stroke(
                        canvas_rect,
                        CornerRadius::same(6),
                        Stroke::new(2.0_f32, palette::ACCENT),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        canvas_rect.center(),
                        Align2::CENTER_CENTER,
                        "松手即可摆放到假桌面（按住 Shift 拖入图片可设为壁纸）",
                        FontId::proportional(14.5),
                        palette::TEXT_PRIMARY,
                    );
                }

                // 键盘微调
                if !ctx.wants_keyboard_input() && self.selected_item_id.is_some() {
                    let (del, dup, dx, dy) = ctx.input(|i| {
                        let step = if i.modifiers.shift { 0.02 } else { 0.004 };
                        let mut dx = 0.0f32;
                        let mut dy = 0.0f32;
                        if i.key_pressed(egui::Key::ArrowLeft) {
                            dx -= step;
                        }
                        if i.key_pressed(egui::Key::ArrowRight) {
                            dx += step;
                        }
                        if i.key_pressed(egui::Key::ArrowUp) {
                            dy -= step;
                        }
                        if i.key_pressed(egui::Key::ArrowDown) {
                            dy += step;
                        }
                        let del = i.key_pressed(egui::Key::Delete);
                        let dup = i.modifiers.ctrl && i.key_pressed(egui::Key::D);
                        (del, dup, dx, dy)
                    });
                    if del {
                        self.delete_selected_item();
                    } else if dup {
                        self.duplicate_selected_item();
                    } else if dx != 0.0 || dy != 0.0 {
                        if let Some(id) = self.selected_item_id {
                            if let Some(it) = self
                                .config
                                .active_scene_mut()
                                .items
                                .iter_mut()
                                .find(|i| i.id == id && !i.locked)
                            {
                                it.x = (it.x + dx).clamp(0.0, (1.0 - it.w).max(0.0));
                                it.y = (it.y + dy).clamp(0.0, (1.0 - it.h).max(0.0));
                                self.mark_changed(true);
                            }
                        }
                    }
                }

                // 底部安静状态行
                ui.add_space(6.0);
                let st = self.engine.status();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} · 已护航 {} 块屏幕",
                            st.desktop_desc, st.active_overlay_count
                        ))
                        .size(11.5)
                        .color(palette::TEXT_MUTED),
                    );
                    if let Some((msg, t)) = &self.toast_msg {
                        if t.elapsed() < Duration::from_secs(4) {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(msg)
                                            .size(12.0)
                                            .color(palette::POSITIVE),
                                    );
                                },
                            );
                        }
                    }
                });
            });
    }

    fn draw_verify_modal(&mut self, ctx: &egui::Context, monitors: &[MonitorInfo]) {
        if !self.show_verify_modal {
            return;
        }
        let mut open = self.show_verify_modal;
        egui::Window::new("录屏视角实拍验证")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(760.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::new()
                    .fill(palette::BG_PANEL)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(16))
                    .stroke(Stroke::new(1.0_f32, palette::BORDER_STRONG)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(&self.verify_msg)
                        .size(12.5)
                        .color(palette::TEXT_SECONDARY),
                );
                ui.add_space(10.0);
                if let Some(tex) = &self.verify_tex {
                    let sz = tex.size_vec2();
                    let w = ui.available_width().min(720.0);
                    let h = w * (sz.y / sz.x.max(1.0));
                    ui.image((tex.id(), Vec2::new(w, h)));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, Some(Icon::Camera), "重新实拍", 30.0).clicked() {
                        self.trigger_verify_capture(ctx, monitors);
                    }
                    ui.label(
                        RichText::new("正常打开的浏览器/软件窗口会按预期显示在假桌面之上。")
                            .size(11.5)
                            .color(palette::TEXT_MUTED),
                    );
                });
            });
        self.show_verify_modal = open;
    }
}

impl eframe::App for DeskCloakApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 锁定深色主题，彻底防止 Windows 浅色系统主题回灌
        if ctx.theme() != egui::Theme::Dark {
            install_cjk_font_and_graphite_theme(ctx, None);
        }

        self.ensure_editor_hwnd_bound(ctx);
        self.handle_tray_events(ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.really_quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            let _ = self.config.save();
        }

        if self.engine_sync_pending && self.last_engine_push.elapsed() >= Duration::from_millis(50)
        {
            self.push_to_engine_now();
        }

        if self.config_save_pending && self.last_save_time.elapsed() >= Duration::from_millis(500) {
            if self.ui_shot_path.is_none() {
                let _ = self.config.save();
            }
            self.config_save_pending = false;
            self.last_save_time = Instant::now();
        }

        let monitors = self.engine.status().monitors;

        self.draw_top_bar(ctx, &monitors);
        self.draw_left_panel(ctx);
        self.draw_right_inspector(ctx);
        self.draw_center_canvas(ctx, &monitors);
        self.draw_verify_modal(ctx, &monitors);

        // --ui-shot 实拍验收逻辑：稳定渲染几帧后 PrintWindow 保存整窗图像并自动退出
        if let Some(shot_path) = self.ui_shot_path.clone() {
            self.ui_shot_frames += 1;
            ctx.request_repaint();
            if self.ui_shot_frames >= 12 && self.editor_hwnd != 0 {
                if let Some((w, h, rgba)) = capture_window_rgba(self.editor_hwnd) {
                    if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
                        let _ = img.save(&shot_path);
                    }
                }
                self.really_quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.ui_shot_path.is_none() {
            let _ = self.config.save();
        }
        self.engine.shutdown();
    }
}

fn draw_canvas_dot_grid(painter: &egui::Painter, rect: Rect) {
    let step = 22.0;
    let dot_col = Color32::from_rgba_unmultiplied(255, 255, 255, 16);
    let mut y = rect.top() + 10.0;
    while y < rect.bottom() {
        let mut x = rect.left() + 10.0;
        while x < rect.right() {
            painter.circle_filled(Pos2::new(x, y), 1.0, dot_col);
            x += step;
        }
        y += step;
    }
}

fn draw_taskbar_guide(painter: &egui::Painter, canvas_rect: Rect, mon: &MonitorInfo) {
    let mw = mon.width.max(1) as f32;
    let mh = mon.height.max(1) as f32;
    let pad_left = (mon.work_left - mon.left).max(0) as f32 / mw;
    let pad_top = (mon.work_top - mon.top).max(0) as f32 / mh;
    let pad_right = ((mon.left + mon.width) - (mon.work_left + mon.work_width)).max(0) as f32 / mw;
    let pad_bottom =
        ((mon.top + mon.height) - (mon.work_top + mon.work_height)).max(0) as f32 / mh;

    let tb_fill = Color32::from_rgba_unmultiplied(0, 0, 0, 62);
    let tb_line = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28));
    if pad_bottom > 0.005 {
        let ly = canvas_rect.bottom() - canvas_rect.height() * pad_bottom;
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(canvas_rect.left(), ly), canvas_rect.max),
            CornerRadius::ZERO,
            tb_fill,
        );
        painter.line_segment(
            [Pos2::new(canvas_rect.left(), ly), Pos2::new(canvas_rect.right(), ly)],
            tb_line,
        );
        painter.text(
            Pos2::new(canvas_rect.right() - 10.0, ly + (canvas_rect.bottom() - ly) * 0.5),
            Align2::RIGHT_CENTER,
            "任务栏安全区",
            FontId::proportional(10.5),
            Color32::from_rgba_unmultiplied(237, 237, 240, 115),
        );
    }
    if pad_top > 0.005 {
        let ly = canvas_rect.top() + canvas_rect.height() * pad_top;
        painter.rect_filled(
            Rect::from_min_max(canvas_rect.min, Pos2::new(canvas_rect.right(), ly)),
            CornerRadius::ZERO,
            tb_fill,
        );
        painter.line_segment(
            [Pos2::new(canvas_rect.left(), ly), Pos2::new(canvas_rect.right(), ly)],
            tb_line,
        );
    }
    if pad_left > 0.005 {
        let lx = canvas_rect.left() + canvas_rect.width() * pad_left;
        painter.rect_filled(
            Rect::from_min_max(canvas_rect.min, Pos2::new(lx, canvas_rect.bottom())),
            CornerRadius::ZERO,
            tb_fill,
        );
        painter.line_segment(
            [Pos2::new(lx, canvas_rect.top()), Pos2::new(lx, canvas_rect.bottom())],
            tb_line,
        );
    }
    if pad_right > 0.005 {
        let lx = canvas_rect.right() - canvas_rect.width() * pad_right;
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(lx, canvas_rect.top()), canvas_rect.max),
            CornerRadius::ZERO,
            tb_fill,
        );
        painter.line_segment(
            [Pos2::new(lx, canvas_rect.top()), Pos2::new(lx, canvas_rect.bottom())],
            tb_line,
        );
    }
}

fn item_kind_icon(kind: &ItemKind) -> Icon {
    match kind {
        ItemKind::FakeIcon { .. } => Icon::Folder,
        ItemKind::ImageSticker { .. } => Icon::Image,
        ItemKind::TextCard { .. } => Icon::Type,
        ItemKind::ClockWidget { .. } => Icon::Clock,
        ItemKind::ZonePanel { .. } => Icon::Layout,
    }
}

fn clean_item_title(item: &DesktopItem) -> String {
    match &item.kind {
        ItemKind::FakeIcon { label, .. } => {
            if label.trim().is_empty() {
                "假图标".into()
            } else {
                label.trim().to_string()
            }
        }
        ItemKind::ImageSticker { path, .. } => Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("图片贴纸")
            .to_string(),
        ItemKind::TextCard { title, body, .. } => {
            if !title.trim().is_empty() {
                title.trim().to_string()
            } else if !body.trim().is_empty() {
                body.trim().chars().take(12).collect()
            } else {
                "空白便签".into()
            }
        }
        ItemKind::ClockWidget { .. } => "实时时钟".into(),
        ItemKind::ZonePanel { title, .. } => {
            if title.trim().is_empty() {
                "分区底板".into()
            } else {
                title.trim().to_string()
            }
        }
    }
}

fn item_screen_rect(canvas: Rect, item: &DesktopItem) -> Rect {
    let min = Pos2::new(
        canvas.left() + item.x * canvas.width(),
        canvas.top() + item.y * canvas.height(),
    );
    let size = Vec2::new(
        (item.w * canvas.width()).max(12.0),
        (item.h * canvas.height()).max(12.0),
    );
    Rect::from_min_size(min, size)
}

fn top_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 20.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(rect.center().x, rect.top()), Pos2::new(rect.center().x, rect.bottom())],
        Stroke::new(1.0_f32, palette::BORDER_SUBTLE),
    );
}

fn hairline_h(ui: &mut Ui) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.center().y), Pos2::new(rect.right(), rect.center().y)],
        Stroke::new(1.0_f32, palette::BORDER_SUBTLE),
    );
    ui.add_space(4.0);
}

fn color_rgb_picker(ui: &mut Ui, rgb: &mut [u8; 3]) -> bool {
    let mut c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let changed = ui.color_edit_button_srgba(&mut c).changed();
    if changed {
        rgb[0] = c.r();
        rgb[1] = c.g();
        rgb[2] = c.b();
    }
    changed
}

fn color_rgba_picker(ui: &mut Ui, rgba: &mut [u8; 4]) -> bool {
    let mut c = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
    let changed = ui.color_edit_button_srgba(&mut c).changed();
    if changed {
        rgba[0] = c.r();
        rgba[1] = c.g();
        rgba[2] = c.b();
        rgba[3] = c.a();
    }
    changed
}

/// 强制锁定 Graphite 深色主题与微软雅黑字体，彻底覆写全部 Visuals 槽位防止浅色主题回灌
fn install_cjk_font_and_graphite_theme(ctx: &egui::Context, shared_font: Option<Arc<Vec<u8>>>) {
    if let Some(bytes) = shared_font {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert(
            "system_cjk".into(),
            Arc::new(FontData::from_owned((*bytes).clone())),
        );
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "system_cjk".into());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("system_cjk".into());
        ctx.set_fonts(fonts);
    }

    ctx.set_theme(egui::Theme::Dark);

    let mut visuals = egui::Visuals::dark();
    visuals.dark_mode = true;
    visuals.override_text_color = Some(palette::TEXT_PRIMARY);
    visuals.panel_fill = palette::BG_PANEL;
    visuals.window_fill = palette::BG_CARD;
    visuals.extreme_bg_color = palette::BG_INPUT;
    visuals.faint_bg_color = palette::BG_CARD;
    visuals.code_bg_color = palette::BG_INPUT;
    visuals.window_stroke = Stroke::new(1.0_f32, palette::BORDER_STRONG);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = palette::ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0_f32, palette::ACCENT);

    // 显式锁死全部控件状态色，杜绝任何惨白控件
    visuals.widgets.noninteractive.bg_fill = palette::BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = palette::BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette::BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette::TEXT_SECONDARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = palette::BG_RAISED;
    visuals.widgets.inactive.weak_bg_fill = palette::BG_RAISED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette::BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette::TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = palette::BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = palette::BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette::BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette::TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = palette::BG_ACTIVE;
    visuals.widgets.active.weak_bg_fill = palette::BG_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, palette::ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, palette::TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    visuals.widgets.open.bg_fill = palette::BG_RAISED;
    visuals.widgets.open.weak_bg_fill = palette::BG_RAISED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, palette::BORDER_STRONG);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, palette::TEXT_PRIMARY);
    visuals.widgets.open.corner_radius = CornerRadius::same(7);

    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals(visuals);

    // 调整全局间距、输入框舒适内边距与滚动条精致度
    ctx.style_mut(|s| {
        s.spacing.text_edit_width = 236.0;
        s.spacing.button_padding = Vec2::new(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
    });
}
