use crate::model::{
    AppConfig, BackgroundConfig, BuiltinIcon, DesktopItem, IconSource, ItemKind, LocalViewMode,
    ScenePreset, WallpaperFit,
};
use crate::overlay::{
    capture_monitor_as_recorder, find_editor_hwnd, set_window_capture_excluded, MonitorInfo,
    OverlayEngineHandle, TrayEvent,
};
use crate::renderer::DesktopRenderer;
use crate::win_icon::extract_file_icon_rgba;
use egui::{
    Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, Frame, Margin, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
    ViewportCommand,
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
    applied_editor_affinity: Option<bool>,
    selected_item_id: Option<u64>,
    selected_monitor_idx: usize,
    drag_mode: Option<DragMode>,
    really_quit: bool,

    // 一键验证录屏视角弹窗
    show_verify_modal: bool,
    verify_tex: Option<TextureHandle>,
    verify_msg: String,

    // 新建场景小输入
    renaming_scene: bool,
    toast_msg: Option<(String, Instant)>,
}

impl DeskCloakApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: AppConfig,
        engine: OverlayEngineHandle,
        shared_font: Option<Arc<Vec<u8>>>,
    ) -> Self {
        install_cjk_font_and_theme(&cc.egui_ctx, shared_font.clone());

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
            applied_editor_affinity: None,
            selected_item_id: None,
            selected_monitor_idx: 0,
            drag_mode: None,
            really_quit: false,
            show_verify_modal: false,
            verify_tex: None,
            verify_msg: String::new(),
            renaming_scene: false,
            toast_msg: None,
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
        if self.editor_hwnd != 0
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
        // 检查时钟组件是否需要每秒/每分更新预览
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

        let pw = 1152u32;
        let ph = ((pw as f32 / aspect.clamp(0.5, 3.5)).round() as u32).clamp(320, 1152);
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
                    "已按录屏采集视角实拍 {}（{}×{}）。若桌面空白处显示的是你的自定义假桌面、且真实桌面杂乱图标与控制台均未入镜，即说明 OBS / 会议 / 微信录屏已 100% 生效。",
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
            self.set_toast("已将拖入图片设为假桌面壁纸");
            return;
        }

        if is_image {
            // 读取图片原始比例，默认宽约 18%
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
            self.set_toast("已将图片作为贴纸摆放到假桌面（按住 Shift 拖入可设为壁纸）");
        } else {
            // 任意程序 / 快捷方式 / 文档 / 文件夹 -> 自动提取真实图标变成假桌面图标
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

    fn draw_top_bar(&mut self, ctx: &egui::Context, monitors: &[MonitorInfo]) {
        egui::TopBottomPanel::top("top_bar")
            .exact_height(52.0)
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(17, 20, 27))
                    .inner_margin(Margin::symmetric(14, 8))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(33, 39, 52))),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("DeskCloak")
                            .size(16.5)
                            .strong()
                            .color(Color32::from_rgb(241, 245, 249)),
                    );

                    ui.add_space(6.0);

                    // 状态胶囊 + 一键开关
                    let (dot_col, status_txt, pill_bg) = if self.config.enabled {
                        (
                            Color32::from_rgb(16, 185, 129),
                            "隐身假桌面生效中",
                            Color32::from_rgba_unmultiplied(16, 185, 129, 26),
                        )
                    } else {
                        (
                            Color32::from_rgb(148, 163, 184),
                            "已暂停",
                            Color32::from_rgba_unmultiplied(148, 163, 184, 24),
                        )
                    };
                    Frame::new()
                        .fill(pill_bg)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(10, 4))
                        .stroke(Stroke::new(1.0_f32, dot_col.linear_multiply(0.45)))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter().circle_filled(rect.center(), 4.0, dot_col);
                                ui.label(RichText::new(status_txt).size(12.5).color(dot_col));
                            });
                        });

                    let toggle_lbl = if self.config.enabled {
                        "暂停"
                    } else {
                        "立即开启"
                    };
                    let toggle_btn = egui::Button::new(RichText::new(toggle_lbl).size(12.5))
                        .fill(if self.config.enabled {
                            Color32::from_rgb(36, 43, 56)
                        } else {
                            Color32::from_rgb(16, 145, 102)
                        })
                        .corner_radius(CornerRadius::same(6));
                    if ui.add(toggle_btn).clicked() {
                        self.config.enabled = !self.config.enabled;
                        self.mark_changed(true);
                    }

                    ui.separator();

                    // 本机肉眼视觉选择（不影响录屏，录屏永远只看到假桌面）
                    ui.label(
                        RichText::new("本机所见：")
                            .size(12.0)
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                    let mut view_changed = false;
                    if ui
                        .selectable_label(
                            self.config.local_view_mode == LocalViewMode::FullRealDesktop,
                            "完整真桌面",
                        )
                        .on_hover_text("推荐：你自己眼睛看到原本完整的真实桌面与图标，鼠标照常操作；OBS/录屏软件只能看到自定义假桌面。")
                        .clicked()
                    {
                        self.config.local_view_mode = LocalViewMode::FullRealDesktop;
                        view_changed = true;
                    }
                    if ui
                        .selectable_label(
                            self.config.local_view_mode == LocalViewMode::RealIconsOverFake,
                            "假桌面+透视真图标",
                        )
                        .on_hover_text("你自己看到“自定义假桌面 + 悬浮真实图标”，方便对照构图又能直接点真图标；OBS/录屏依然完全看不到真图标。")
                        .clicked()
                    {
                        self.config.local_view_mode = LocalViewMode::RealIconsOverFake;
                        view_changed = true;
                    }
                    if view_changed {
                        self.mark_changed(true);
                    }

                    // 右侧动作区
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("彻底退出")
                                        .size(12.0)
                                        .color(Color32::from_rgb(248, 113, 113)),
                                )
                                .fill(Color32::from_rgb(36, 26, 30))
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .on_hover_text("关闭程序并立即撤下所有假桌面层，完全恢复系统桌面")
                            .clicked()
                        {
                            self.really_quit = true;
                            let _ = self.config.save();
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }

                        if ui
                            .add(
                                egui::Button::new(RichText::new("隐藏到托盘").size(12.0))
                                    .corner_radius(CornerRadius::same(6)),
                            )
                            .on_hover_text("隐藏控制台窗口，假桌面在后台零开销持续生效")
                            .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("验证录屏视角")
                                        .size(12.5)
                                        .color(Color32::from_rgb(239, 246, 255)),
                                )
                                .fill(Color32::from_rgb(37, 99, 235))
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .on_hover_text("按 OBS 同原理实拍当前屏幕，亲眼确认录屏画面里只有干净假桌面")
                            .clicked()
                        {
                            self.trigger_verify_capture(ctx, monitors);
                        }

                        if ui
                            .checkbox(
                                &mut self.config.exclude_editor_from_capture,
                                RichText::new("控制台隐身").size(12.0),
                            )
                            .on_hover_text("勾选后，即使正在录屏时打开本控制台调整假桌面，OBS 等录屏软件也完全拍不到本窗口")
                            .changed()
                        {
                            self.config_save_pending = true;
                        }
                    });
                });
            });
    }

    fn draw_left_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("left_panel")
            .exact_width(232.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(20, 24, 33))
                    .inner_margin(Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(33, 39, 52))),
            )
            .show(ctx, |ui| {
                // 1. 场景预设区
                ui.horizontal(|ui| {
                    section_heading(ui, "假桌面方案");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("+ 新建")
                            .on_hover_text("基于空白渐变创建新方案")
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
                    });
                });
                ui.add_space(4.0);

                let mut switch_to: Option<String> = None;
                let mut delete_scene_id: Option<String> = None;
                let scene_count = self.config.scenes.len();
                let active_id = self.config.active_scene_id.clone();

                egui::ScrollArea::vertical()
                    .id_salt("scenes_scroll")
                    .max_height(132.0)
                    .show(ui, |ui| {
                        for sc in &self.config.scenes {
                            let is_active = sc.id == active_id;
                            let row_bg = if is_active {
                                Color32::from_rgba_unmultiplied(59, 130, 246, 40)
                            } else {
                                Color32::TRANSPARENT
                            };
                            Frame::new()
                                .fill(row_bg)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let lbl = ui.selectable_label(
                                            is_active,
                                            RichText::new(&sc.name).size(13.0),
                                        );
                                        if lbl.clicked() && !is_active {
                                            switch_to = Some(sc.id.clone());
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if scene_count > 1
                                                    && ui
                                                        .small_button("×")
                                                        .on_hover_text("删除方案")
                                                        .clicked()
                                                {
                                                    delete_scene_id = Some(sc.id.clone());
                                                }
                                            },
                                        );
                                    });
                                });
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

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if self.renaming_scene {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.config.active_scene_mut().name)
                                .desired_width(142.0),
                        );
                        if resp.changed() {
                            self.config_save_pending = true;
                        }
                        if ui.small_button("完成").clicked() || resp.lost_focus() {
                            self.renaming_scene = false;
                            self.push_to_engine_now();
                        }
                    } else {
                        if ui.small_button("重命名当前方案").clicked() {
                            self.renaming_scene = true;
                        }
                        if ui.small_button("复制方案").clicked() {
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
                    }
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                // 2. 快捷摆放工具箱
                section_heading(ui, "向假桌面摆放元素");
                ui.add_space(6.0);

                egui::Grid::new("add_items_grid")
                    .num_columns(2)
                    .spacing([6.0, 6.0])
                    .show(ui, |ui| {
                        let btn_sz = Vec2::new(99.0, 30.0);
                        if ui
                            .add_sized(btn_sz, egui::Button::new("+ 假桌面图标"))
                            .clicked()
                        {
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
                        if ui
                            .add_sized(btn_sz, egui::Button::new("+ 导入程序图标"))
                            .on_hover_text("选择任意本地 .exe / .lnk / 图片提取成假桌面图标")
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

                        if ui
                            .add_sized(btn_sz, egui::Button::new("+ 图片 / Logo"))
                            .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_title("选择要摆放的图片或透明 PNG Logo")
                                .add_filter("图片文件", &["png", "jpg", "jpeg", "webp", "bmp"])
                                .pick_file()
                            {
                                self.add_dropped_file(&p, 0.5, 0.45, false);
                            }
                        }
                        if ui
                            .add_sized(btn_sz, egui::Button::new("+ 文字 / 便签"))
                            .clicked()
                        {
                            self.add_item(DesktopItem {
                                id: 0,
                                x: 0.36,
                                y: 0.38,
                                w: 0.25,
                                h: 0.15,
                                opacity: 1.0,
                                visible: true,
                                locked: false,
                                kind: ItemKind::TextCard {
                                    title: "自定义便签".into(),
                                    body: "点击右侧属性面板编辑内容，支持透明纯文字水印或卡片模式。".into(),
                                    text_color: [244, 247, 252],
                                    bg_color: [18, 24, 38, 210],
                                    font_size: 16.0,
                                    corner_radius: 14.0,
                                    show_background: true,
                                },
                            });
                        }
                        ui.end_row();

                        if ui
                            .add_sized(btn_sz, egui::Button::new("+ 实时时钟"))
                            .clicked()
                        {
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
                                    bg_color: [16, 21, 32, 175],
                                    show_seconds: false,
                                    show_date: true,
                                    show_background: true,
                                },
                            });
                        }
                        if ui
                            .add_sized(btn_sz, egui::Button::new("+ 分区底板"))
                            .clicked()
                        {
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
                                    bg_color: [15, 20, 32, 145],
                                    border_color: [148, 163, 184, 75],
                                    title_color: [226, 232, 240],
                                    corner_radius: 14.0,
                                },
                            });
                        }
                        ui.end_row();
                    });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                // 3. 图层列表
                ui.horizontal(|ui| {
                    section_heading(ui, "已摆放图层");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cnt = self.config.active_scene().items.len();
                        ui.label(
                            RichText::new(format!("{cnt} 项"))
                                .size(11.5)
                                .color(Color32::from_rgb(120, 134, 155)),
                        );
                    });
                });
                ui.add_space(4.0);

                // 图层项列表（顶部元素在前显示）
                let mut select_id: Option<u64> = None;
                let mut toggle_vis: Option<u64> = None;
                let mut move_req: Option<(u64, i32)> = None;
                let mut del_id: Option<u64> = None;

                let items_snapshot: Vec<(u64, String, bool, bool)> = self
                    .config
                    .active_scene()
                    .items
                    .iter()
                    .rev()
                    .map(|it| (it.id, it.display_name(), it.visible, it.locked))
                    .collect();

                if items_snapshot.is_empty() {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("当前画布无摆件（纯净壁纸）\n点击上方按钮或直接把图片/程序拖进画布")
                            .size(12.0)
                            .color(Color32::from_rgb(115, 128, 150)),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("layers_scroll")
                        .show(ui, |ui| {
                            for (id, name, visible, locked) in items_snapshot {
                                let selected = self.selected_item_id == Some(id);
                                let bg = if selected {
                                    Color32::from_rgba_unmultiplied(59, 130, 246, 46)
                                } else {
                                    Color32::from_rgb(24, 29, 40)
                                };
                                Frame::new()
                                    .fill(bg)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(7, 4))
                                    .stroke(if selected {
                                        Stroke::new(1.0_f32, Color32::from_rgb(59, 130, 246))
                                    } else {
                                        Stroke::NONE
                                    })
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let vis_txt = if visible { "显" } else { "隐" };
                                            if ui
                                                .small_button(vis_txt)
                                                .on_hover_text("显示/隐藏图层")
                                                .clicked()
                                            {
                                                toggle_vis = Some(id);
                                            }
                                            let disp = if locked {
                                                format!("[锁] {name}")
                                            } else {
                                                name
                                            };
                                            let resp = ui.add(
                                                egui::Label::new(
                                                    RichText::new(disp).size(12.0).color(
                                                        if visible {
                                                            Color32::from_rgb(226, 232, 240)
                                                        } else {
                                                            Color32::from_rgb(100, 116, 139)
                                                        },
                                                    ),
                                                )
                                                .truncate()
                                                .sense(Sense::click()),
                                            );
                                            if resp.clicked() {
                                                select_id = Some(id);
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("×").clicked() {
                                                        del_id = Some(id);
                                                    }
                                                    if ui
                                                        .small_button("↓")
                                                        .on_hover_text("下移一层")
                                                        .clicked()
                                                    {
                                                        move_req = Some((id, -1));
                                                    }
                                                    if ui
                                                        .small_button("↑")
                                                        .on_hover_text("上移一层")
                                                        .clicked()
                                                    {
                                                        move_req = Some((id, 1));
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(3.0);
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

    fn draw_right_inspector(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("right_panel")
            .exact_width(292.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(20, 24, 33))
                    .inner_margin(Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(33, 39, 52))),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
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
        section_heading(ui, "假桌面壁纸与背景");
        ui.add_space(4.0);
        ui.label(
            RichText::new("点选画布中的摆件可编辑其属性；点击空白处回到背景设置。")
                .size(11.5)
                .color(Color32::from_rgb(130, 144, 166)),
        );
        ui.add_space(10.0);

        let cur_kind = match self.config.active_scene().background {
            BackgroundConfig::Solid { .. } => 0,
            BackgroundConfig::Gradient { .. } => 1,
            BackgroundConfig::Image { .. } => 2,
        };

        let mut new_kind = cur_kind;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut new_kind, 1, "高级渐变");
            ui.selectable_value(&mut new_kind, 2, "本地图片壁纸");
            ui.selectable_value(&mut new_kind, 0, "纯色");
        });

        if new_kind != cur_kind {
            self.config.active_scene_mut().background = match new_kind {
                0 => BackgroundConfig::Solid {
                    color: [18, 24, 38],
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

        ui.add_space(10.0);
        let mut changed = false;

        match &mut self.config.active_scene_mut().background {
            BackgroundConfig::Solid { color } => {
                ui.horizontal(|ui| {
                    ui.label("背景颜色");
                    changed |= color_rgb_picker(ui, color);
                });
                ui.add_space(8.0);
                ui.label(RichText::new("快捷纯色").size(12.0).color(Color32::from_rgb(148, 163, 184)));
                ui.horizontal_wrapped(|ui| {
                    for (name, c) in [
                        ("深海灰", [18, 24, 38]),
                        ("石墨黑", [17, 19, 24]),
                        ("午夜蓝", [15, 28, 52]),
                        ("冷青灰", [24, 38, 46]),
                        ("极简白", [236, 240, 246]),
                    ] {
                        if ui.small_button(name).clicked() {
                            *color = c;
                            changed = true;
                        }
                    }
                });
            }
            BackgroundConfig::Gradient {
                top_left,
                bottom_right,
                subtle_grid,
            } => {
                ui.horizontal(|ui| {
                    ui.label("左上颜色");
                    changed |= color_rgb_picker(ui, top_left);
                    ui.add_space(8.0);
                    ui.label("右下颜色");
                    changed |= color_rgb_picker(ui, bottom_right);
                });
                ui.add_space(6.0);
                changed |= ui.checkbox(subtle_grid, "叠加精致暗纹网格").changed();

                ui.add_space(10.0);
                ui.label(
                    RichText::new("一键精选壁纸配色")
                        .size(12.0)
                        .color(Color32::from_rgb(148, 163, 184)),
                );
                ui.add_space(4.0);
                let palettes: [(&str, [u8; 3], [u8; 3]); 6] = [
                    ("深海静谧", [18, 32, 54], [10, 15, 28]),
                    ("曜石暗灰", [24, 28, 38], [12, 14, 19]),
                    ("松林深翠", [16, 40, 44], [10, 20, 24]),
                    ("晴空浅雾", [214, 228, 245], [238, 242, 248]),
                    ("暖砂米灰", [46, 38, 34], [22, 20, 22]),
                    ("极地靛青", [22, 42, 68], [14, 24, 42]),
                ];
                egui::Grid::new("grad_presets")
                    .num_columns(2)
                    .spacing([6.0, 6.0])
                    .show(ui, |ui| {
                        for (i, (name, c1, c2)) in palettes.iter().enumerate() {
                            if ui.add_sized(Vec2::new(126.0, 26.0), egui::Button::new(*name)).clicked() {
                                *top_left = *c1;
                                *bottom_right = *c2;
                                changed = true;
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
            }
            BackgroundConfig::Image {
                path,
                fit,
                darken,
                blur,
            } => {
                if ui
                    .add_sized(Vec2::new(260.0, 32.0), egui::Button::new("选择本地壁纸图片..."))
                    .clicked()
                {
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
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(path.as_str())
                            .size(11.0)
                            .color(Color32::from_rgb(130, 144, 166)),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("填充方式");
                    changed |= ui.selectable_value(fit, WallpaperFit::Cover, "铺满裁剪").changed();
                    changed |= ui.selectable_value(fit, WallpaperFit::Contain, "完整适应").changed();
                    changed |= ui.selectable_value(fit, WallpaperFit::Stretch, "拉伸").changed();
                });
                ui.add_space(6.0);
                changed |= ui
                    .add(egui::Slider::new(darken, 0.0..=0.75).text("画面压暗"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(blur, 0.0..=12.0).text("背景虚化"))
                    .changed();
            }
        }

        if changed {
            self.mark_changed(true);
        }
    }

    fn draw_item_inspector(&mut self, ui: &mut Ui, sel_id: u64) {
        ui.horizontal(|ui| {
            section_heading(ui, "摆件属性");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("背景设置").clicked() {
                    self.selected_item_id = None;
                }
            });
        });
        ui.add_space(6.0);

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
            // 快捷操作行
            ui.horizontal(|ui| {
                if ui.small_button("复制").clicked() {
                    req_dup = true;
                }
                if ui.small_button("上移").clicked() {
                    req_layer = Some(1);
                }
                if ui.small_button("下移").clicked() {
                    req_layer = Some(-1);
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("删除").color(Color32::from_rgb(248, 113, 113)),
                        )
                        .small(),
                    )
                    .clicked()
                {
                    req_delete = true;
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut item.visible, "显示").changed();
                changed |= ui.checkbox(&mut item.locked, "锁定位置").changed();
            });

            ui.add_space(4.0);
            changed |= ui
                .add(egui::Slider::new(&mut item.opacity, 0.1..=1.0).text("不透明度"))
                .changed();

            ui.add_space(6.0);
            ui.collapsing("位置与尺寸（相对屏幕比例）", |ui| {
                let mut x_pct = item.x * 100.0;
                let mut y_pct = item.y * 100.0;
                let mut w_pct = item.w * 100.0;
                let mut h_pct = item.h * 100.0;
                if ui.add(egui::Slider::new(&mut x_pct, 0.0..=98.0).text("X (%)")).changed() {
                    item.x = x_pct / 100.0;
                    changed = true;
                }
                if ui.add(egui::Slider::new(&mut y_pct, 0.0..=98.0).text("Y (%)")).changed() {
                    item.y = y_pct / 100.0;
                    changed = true;
                }
                if ui.add(egui::Slider::new(&mut w_pct, 2.0..=100.0).text("宽 (%)")).changed() {
                    item.w = w_pct / 100.0;
                    changed = true;
                }
                if ui.add(egui::Slider::new(&mut h_pct, 3.0..=100.0).text("高 (%)")).changed() {
                    item.h = h_pct / 100.0;
                    changed = true;
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            match &mut item.kind {
                ItemKind::FakeIcon {
                    label,
                    icon,
                    text_color,
                } => {
                    ui.label("图标名称");
                    changed |= ui.text_edit_singleline(label).changed();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("名称颜色");
                        changed |= color_rgb_picker(ui, text_color);
                    });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("内置经典图标")
                            .size(12.0)
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                    egui::Grid::new("builtin_icons_grid")
                        .num_columns(2)
                        .spacing([5.0, 5.0])
                        .show(ui, |ui| {
                            for (i, bi) in BuiltinIcon::ALL.iter().enumerate() {
                                let is_sel = matches!(icon, IconSource::Builtin { icon: cur } if cur == bi);
                                if ui
                                    .add_sized(
                                        Vec2::new(124.0, 25.0),
                                        egui::Button::new(bi.label_zh()).selected(is_sel),
                                    )
                                    .clicked()
                                {
                                    *icon = IconSource::Builtin { icon: *bi };
                                    changed = true;
                                }
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });

                    ui.add_space(8.0);
                    if ui
                        .add_sized(
                            Vec2::new(258.0, 30.0),
                            egui::Button::new("从本地程序 / 快捷方式 / 图片提取图标..."),
                        )
                        .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_title("选择 .exe / .lnk / .ico / 图片")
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
                    if let IconSource::FilePath { path } = icon {
                        ui.label(
                            RichText::new(format!("来源：{path}"))
                                .size(11.0)
                                .color(Color32::from_rgb(130, 144, 166)),
                        );
                    }
                }

                ItemKind::ImageSticker {
                    path,
                    corner_radius,
                    shadow,
                } => {
                    if ui
                        .add_sized(Vec2::new(258.0, 30.0), egui::Button::new("更换图片 / Logo..."))
                        .clicked()
                    {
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
                        ui.label(
                            RichText::new(path.as_str())
                                .size(11.0)
                                .color(Color32::from_rgb(130, 144, 166)),
                        );
                    }
                    ui.add_space(6.0);
                    changed |= ui
                        .add(egui::Slider::new(corner_radius, 0.0..=64.0).text("圆角"))
                        .changed();
                    changed |= ui.checkbox(shadow, "显示柔和投影").changed();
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
                    ui.label("标题（留空则仅显示正文）");
                    changed |= ui.text_edit_singleline(title).changed();
                    ui.add_space(6.0);
                    ui.label("正文内容");
                    changed |= ui
                        .add(
                            egui::TextEdit::multiline(body)
                                .desired_rows(4)
                                .desired_width(260.0),
                        )
                        .changed();
                    ui.add_space(6.0);
                    changed |= ui
                        .add(egui::Slider::new(font_size, 11.0..=48.0).text("字号"))
                        .changed();
                    ui.horizontal(|ui| {
                        ui.label("文字颜色");
                        changed |= color_rgb_picker(ui, text_color);
                    });
                    ui.add_space(6.0);
                    changed |= ui.checkbox(show_background, "显示半透明卡片底板").changed();
                    if *show_background {
                        ui.horizontal(|ui| {
                            ui.label("卡片底色");
                            changed |= color_rgba_picker(ui, bg_color);
                        });
                        changed |= ui
                            .add(egui::Slider::new(corner_radius, 0.0..=36.0).text("圆角"))
                            .changed();
                    }
                }

                ItemKind::ClockWidget {
                    text_color,
                    bg_color,
                    show_seconds,
                    show_date,
                    show_background,
                } => {
                    changed |= ui.checkbox(show_seconds, "显示秒数（HH:MM:SS）").changed();
                    changed |= ui.checkbox(show_date, "显示日期与星期").changed();
                    changed |= ui.checkbox(show_background, "显示磨砂底板").changed();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("文字颜色");
                        changed |= color_rgb_picker(ui, text_color);
                    });
                    if *show_background {
                        ui.horizontal(|ui| {
                            ui.label("底板颜色");
                            changed |= color_rgba_picker(ui, bg_color);
                        });
                    }
                }

                ItemKind::ZonePanel {
                    title,
                    bg_color,
                    border_color,
                    title_color,
                    corner_radius,
                } => {
                    ui.label("分区标题");
                    changed |= ui.text_edit_singleline(title).changed();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("标题色");
                        changed |= color_rgb_picker(ui, title_color);
                    });
                    ui.horizontal(|ui| {
                        ui.label("底板色");
                        changed |= color_rgba_picker(ui, bg_color);
                    });
                    ui.horizontal(|ui| {
                        ui.label("边框色");
                        changed |= color_rgba_picker(ui, border_color);
                    });
                    changed |= ui
                        .add(egui::Slider::new(corner_radius, 0.0..=32.0).text("圆角"))
                        .changed();
                }
            }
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
                    .fill(Color32::from_rgb(13, 16, 22))
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                // 画布顶部轻量条
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("录屏观众看到的假桌面画布")
                            .size(13.0)
                            .strong()
                            .color(Color32::from_rgb(226, 232, 240)),
                    );

                    if monitors.len() > 1 {
                        ui.separator();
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
                            let mut mon_on =
                                all_enabled || self.config.enabled_monitors.contains(&mon.device_name);
                            if ui.checkbox(&mut mon_on, "对此屏生效").changed() {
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
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("直接把图片、.exe 或快捷方式拖进画布即可摆放")
                                .size(11.5)
                                .color(Color32::from_rgb(120, 134, 155)),
                        );
                        ui.separator();
                        if ui
                            .checkbox(
                                &mut self.config.snap_to_grid,
                                RichText::new("网格对齐").size(12.0),
                            )
                            .changed()
                        {
                            self.config_save_pending = true;
                        }
                    });
                });

                ui.add_space(10.0);

                // 计算居中且保持真实屏幕长宽比的画布矩形
                let avail = ui.available_size();
                let bottom_reserve = 26.0;
                let max_w = (avail.x - 4.0).max(200.0);
                let max_h = (avail.y - bottom_reserve).max(160.0);
                let (cw, ch) = if max_w / max_h > aspect {
                    (max_h * aspect, max_h)
                } else {
                    (max_w, max_w / aspect)
                };

                let (outer_rect, _) =
                    ui.allocate_exact_size(Vec2::new(avail.x, max_h), Sense::hover());
                let canvas_rect = Rect::from_center_size(outer_rect.center(), Vec2::new(cw, ch));

                let painter = ui.painter();
                // 画布外框与阴影
                painter.rect_filled(
                    canvas_rect.expand(2.0),
                    CornerRadius::same(8),
                    Color32::from_rgb(38, 46, 62),
                );

                if let Some(tex) = &self.preview_tex {
                    painter.image(
                        tex.id(),
                        canvas_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }

                // 标出系统任务栏安全区参考线（支持底/顶/左/右任意任务栏停靠位置）
                if let Some(mon) = &active_mon {
                    let mw = mon.width.max(1) as f32;
                    let mh = mon.height.max(1) as f32;
                    let pad_left = (mon.work_left - mon.left).max(0) as f32 / mw;
                    let pad_top = (mon.work_top - mon.top).max(0) as f32 / mh;
                    let pad_right =
                        ((mon.left + mon.width) - (mon.work_left + mon.work_width)).max(0) as f32
                            / mw;
                    let pad_bottom =
                        ((mon.top + mon.height) - (mon.work_top + mon.work_height)).max(0) as f32
                            / mh;

                    let tb_fill = Color32::from_rgba_unmultiplied(0, 0, 0, 58);
                    let tb_line = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(148, 163, 184, 110));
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
                            Pos2::new(canvas_rect.right() - 8.0, ly + 4.0),
                            egui::Align2::RIGHT_TOP,
                            "系统任务栏区域（真实任务栏始终显示在上方）",
                            egui::FontId::proportional(10.5),
                            Color32::from_rgba_unmultiplied(203, 213, 225, 160),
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

                // 交互区域：命中测试、拖拽移动、右下角缩放
                let resp = ui.interact(
                    canvas_rect,
                    egui::Id::new("fake_desktop_canvas_interact"),
                    Sense::click_and_drag(),
                );

                let handle_sz = 10.0;
                let pointer_pos = ctx.input(|i| i.pointer.interact_pos());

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
                            Stroke::new(1.8_f32, Color32::from_rgb(59, 130, 246)),
                            StrokeKind::Outside,
                        );
                        if !item.locked {
                            let h_rect = Rect::from_min_max(
                                Pos2::new(r.right() - handle_sz, r.bottom() - handle_sz),
                                r.max,
                            );
                            painter.rect_filled(
                                h_rect,
                                CornerRadius::same(2),
                                Color32::from_rgb(59, 130, 246),
                            );
                            painter.rect_stroke(
                                h_rect,
                                CornerRadius::same(2),
                                Stroke::new(1.0_f32, Color32::WHITE),
                                StrokeKind::Inside,
                            );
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

                // 处理鼠标按下（开始拖动或缩放）
                if resp.drag_started() || resp.clicked() {
                    if let Some(p) = pointer_pos {
                        let norm_x = (p.x - canvas_rect.left()) / canvas_rect.width();
                        let norm_y = (p.y - canvas_rect.top()) / canvas_rect.height();

                        // 优先检查当前选中元素的缩放手柄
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
                                let h_rect = Rect::from_min_max(
                                    Pos2::new(r.right() - handle_sz - 4.0, r.bottom() - handle_sz - 4.0),
                                    Pos2::new(r.right() + 4.0, r.bottom() + 4.0),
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
                            // 从顶层向底层查找命中的摆件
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

                // 拖动中实时更新坐标与预览
                if resp.dragged() {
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
                    self.push_to_engine_now();
                }

                // 处理系统文件直接拖入画布！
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

                // 拖放悬停提示框
                let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
                if hovering_files {
                    painter.rect_filled(
                        canvas_rect,
                        CornerRadius::same(6),
                        Color32::from_rgba_unmultiplied(37, 99, 235, 55),
                    );
                    painter.rect_stroke(
                        canvas_rect,
                        CornerRadius::same(6),
                        Stroke::new(2.0_f32, Color32::from_rgb(96, 165, 250)),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        canvas_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "松手即可摆放到假桌面（按住 Shift 拖入图片可设为壁纸）",
                        egui::FontId::proportional(16.0),
                        Color32::WHITE,
                    );
                }

                // 键盘快捷微调（未在输入框编辑时）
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

                // 底部状态行
                ui.add_space(6.0);
                let st = self.engine.status();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "引擎状态：{} · 已护航 {} 块屏幕",
                            st.desktop_desc, st.active_overlay_count
                        ))
                        .size(11.5)
                        .color(Color32::from_rgb(120, 134, 155)),
                    );
                    if let Some((msg, t)) = &self.toast_msg {
                        if t.elapsed() < Duration::from_secs(4) {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(msg)
                                            .size(12.0)
                                            .color(Color32::from_rgb(52, 211, 153)),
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
        egui::Window::new("录屏视角实拍验证（OBS 实际看到的画面）")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(760.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(&self.verify_msg)
                        .size(12.5)
                        .color(Color32::from_rgb(203, 213, 225)),
                );
                ui.add_space(8.0);
                if let Some(tex) = &self.verify_tex {
                    let sz = tex.size_vec2();
                    let w = ui.available_width().min(720.0);
                    let h = w * (sz.y / sz.x.max(1.0));
                    ui.image((tex.id(), Vec2::new(w, h)));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("重新实拍").clicked() {
                        self.trigger_verify_capture(ctx, monitors);
                    }
                    ui.label(
                        RichText::new("提示：如果你开启了其他普通应用窗口，它们会正常出现在假桌面之上。")
                            .size(11.5)
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                });
            });
        self.show_verify_modal = open;
    }
}

impl eframe::App for DeskCloakApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ensure_editor_hwnd_bound(ctx);
        self.handle_tray_events(ctx);

        // 拦截右上角 X：默认隐藏到托盘，只有点“彻底退出”时才关闭整个程序
        if ctx.input(|i| i.viewport().close_requested()) && !self.really_quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            let _ = self.config.save();
        }

        // 节流把拖拽改动同步到真实假桌面（~20fps，兼顾跟手与低开销）
        if self.engine_sync_pending && self.last_engine_push.elapsed() >= Duration::from_millis(50)
        {
            self.push_to_engine_now();
        }

        // 自动防抖保存配置 JSON
        if self.config_save_pending && self.last_save_time.elapsed() >= Duration::from_millis(500) {
            let _ = self.config.save();
            self.config_save_pending = false;
            self.last_save_time = Instant::now();
        }

        let monitors = self.engine.status().monitors;

        self.draw_top_bar(ctx, &monitors);
        self.draw_left_panel(ctx);
        self.draw_right_inspector(ctx);
        self.draw_center_canvas(ctx, &monitors);
        self.draw_verify_modal(ctx, &monitors);

        // 保持时钟预览与托盘事件低开销响应
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.config.save();
        self.engine.shutdown();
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

fn section_heading(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(13.0)
            .strong()
            .color(Color32::from_rgb(226, 232, 240)),
    );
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

fn install_cjk_font_and_theme(ctx: &egui::Context, shared_font: Option<Arc<Vec<u8>>>) {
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

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::from_rgb(20, 24, 33);
    visuals.panel_fill = Color32::from_rgb(17, 20, 27);
    visuals.extreme_bg_color = Color32::from_rgb(13, 16, 22);
    visuals.selection.bg_fill = Color32::from_rgb(37, 99, 235);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(147, 197, 253));
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 36, 49);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(27, 32, 44);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(41, 49, 66);
    visuals.widgets.active.bg_fill = Color32::from_rgb(48, 59, 80);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(38, 45, 60));
    visuals.window_corner_radius = CornerRadius::same(10);
    ctx.set_visuals(visuals);
}
