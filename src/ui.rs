use crate::model::{
    AppConfig, BackgroundConfig, BackgroundKind, BuiltinIcon, DesktopIconGrid, DesktopItem,
    IconSource, ItemKind, LocalViewMode, SceneHistory, ScenePreset, UiTheme, WallpaperFit,
};
use crate::platform::{
    apply_window_titlebar_theme, bring_editor_to_foreground_on_ui_thread,
    capture_monitor_as_recorder, capture_window_rgba, find_editor_hwnd, is_window_visible,
    open_directory_in_file_manager, set_window_capture_excluded, EngineStatus, MonitorInfo,
    OverlayEngineHandle, TrayEvent,
};
use crate::renderer::{probe_image_info, DesktopRenderer};
use crate::widgets::{
    custom_slider, gradient_swatch_card, icon_button, icon_button_enabled, inspector_card,
    paint_brand_mark, paint_icon, primary_button, secondary_button, segmented_control,
    toggle_switch, tool_tile_button, Icon, ThemePalette,
};
use crate::icons::{
    extract_file_icon_rgba, pick_shortcut_or_program_file, resolve_desktop_display_name,
};
use egui::{
    Align2, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions,
    Ui, Vec2, ViewportCommand,
};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

enum FilePickTarget {
    ImportProgram,
    AddImageSticker,
    SetWallpaper { scene_id: String },
    ReplaceIconSource { scene_id: String, item_id: u64 },
    ReplaceStickerImage { scene_id: String, item_id: u64 },
    ImportScenePreset,
    ExportScenePreset { scene: ScenePreset },
    ExportDesktopPng { scene: ScenePreset, width: u32, height: u32 },
}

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
    applied_theme: Option<UiTheme>,
    applied_titlebar_theme: Option<UiTheme>,
    applied_editor_affinity: Option<bool>,
    editor_was_visible: bool,
    affinity_refresh_frames: u8,
    selected_item_id: Option<u64>,
    selected_monitor_idx: usize,
    drag_mode: Option<DragMode>,
    drag_orig_slot: Option<(usize, usize)>,
    drag_target_slot: Option<(usize, usize)>,
    snap_guide_x: Option<f32>,
    snap_guide_y: Option<f32>,
    really_quit: bool,

    show_verify_modal: bool,
    verify_tex: Option<TextureHandle>,
    verify_msg: String,

    show_compat_modal: bool,
    show_projection_viewport: bool,
    history: SceneHistory,
    drag_start_snapshot: Option<ScenePreset>,
    last_inspector_edit_at: Option<Instant>,

    renaming_scene: bool,
    focus_rename_box: bool,
    scroll_to_active_scene: bool,
    toast_msg: Option<(String, Instant)>,
    pending_file_pick: Option<(FilePickTarget, mpsc::Receiver<Option<PathBuf>>)>,

    ui_shot_path: Option<String>,
    ui_shot_frames: u32,
    #[cfg(test)]
    test_config_path: Option<std::path::PathBuf>,
}

impl DeskCloakApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config: AppConfig,
        engine: OverlayEngineHandle,
        shared_font: Option<Arc<Vec<u8>>>,
        ui_shot_path: Option<String>,
    ) -> Self {
        install_cjk_font(&cc.egui_ctx, shared_font.clone());
        apply_egui_theme(&cc.egui_ctx, config.ui_theme);

        let first_sel = if ui_shot_path.is_some() {
            config.active_scene().items.first().map(|it| it.id)
        } else {
            None
        };
        let initial_compat_modal =
            ui_shot_path.is_some() && std::env::args().any(|a| a == "--shot-compat");
        let initial_theme = config.ui_theme;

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
            applied_theme: Some(initial_theme),
            applied_titlebar_theme: None,
            applied_editor_affinity: None,
            editor_was_visible: false,
            affinity_refresh_frames: 0,
            selected_item_id: first_sel,
            selected_monitor_idx: 0,
            drag_mode: None,
            drag_orig_slot: None,
            drag_target_slot: None,
            snap_guide_x: None,
            snap_guide_y: None,
            really_quit: false,
            show_verify_modal: false,
            verify_tex: None,
            verify_msg: String::new(),
            show_compat_modal: initial_compat_modal,
            show_projection_viewport: false,
            history: SceneHistory::new(50),
            drag_start_snapshot: None,
            last_inspector_edit_at: None,
            renaming_scene: false,
            focus_rename_box: false,
            scroll_to_active_scene: false,
            toast_msg: None,
            pending_file_pick: None,
            ui_shot_path,
            ui_shot_frames: 0,
            #[cfg(test)]
            test_config_path: None,
        }
    }

    fn palette(&self) -> ThemePalette {
        ThemePalette::for_theme(self.config.ui_theme)
    }

    fn mark_changed(&mut self, immediate_commit: bool) {
        self.config.active_scene_mut().sync_background_memory();
        self.preview_dirty = true;
        self.engine_sync_pending = true;
        self.config_save_pending = true;
        if immediate_commit {
            self.push_to_engine_now();
            self.save_config_now();
        }
    }

    fn save_config_now(&mut self) {
        if self.ui_shot_path.is_none() {
            #[cfg(test)]
            let res = if let Some(p) = &self.test_config_path {
                self.config.save_to_path(p)
            } else {
                self.config.save()
            };
            #[cfg(not(test))]
            let res = self.config.save();
            if let Err(e) = res {
                self.set_toast(format!("配置保存失败：{e}"));
            }
        }
        self.config_save_pending = false;
        self.last_save_time = Instant::now();
    }

    fn push_to_engine_now(&mut self) {
        self.engine.apply_config(self.config.clone());
        self.engine_sync_pending = false;
        self.last_engine_push = Instant::now();
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast_msg = Some((msg.into(), Instant::now()));
    }

    fn record_undo_snapshot(&mut self) {
        let snap = self.config.active_scene().clone();
        self.history.record(snap);
    }

    fn record_inspector_before_snapshot(&mut self, before: ScenePreset) {
        let should_push = self
            .last_inspector_edit_at
            .map(|t| t.elapsed() >= Duration::from_millis(600))
            .unwrap_or(true);
        if should_push {
            self.history.record(before);
        }
        self.last_inspector_edit_at = Some(Instant::now());
    }

    fn perform_undo(&mut self) {
        let current = self.config.active_scene().clone();
        if let Some(prev) = self.history.undo(current) {
            *self.config.active_scene_mut() = prev;
            if let Some(sel) = self.selected_item_id {
                if !self
                    .config
                    .active_scene()
                    .items
                    .iter()
                    .any(|it| it.id == sel)
                {
                    self.selected_item_id = None;
                }
            }
            self.last_inspector_edit_at = None;
            self.mark_changed(true);
            self.set_toast("已撤销上一步编辑");
        }
    }

    fn perform_redo(&mut self) {
        let current = self.config.active_scene().clone();
        if let Some(next) = self.history.redo(current) {
            *self.config.active_scene_mut() = next;
            if let Some(sel) = self.selected_item_id {
                if !self
                    .config
                    .active_scene()
                    .items
                    .iter()
                    .any(|it| it.id == sel)
                {
                    self.selected_item_id = None;
                }
            }
            self.last_inspector_edit_at = None;
            self.mark_changed(true);
            self.set_toast("已重做编辑");
        }
    }

    /// 在独立 STA 后台线程打开文件选择框，绝不在 eframe::update 主循环中同步阻塞，
    /// 避免第三方外壳扩展（如 360/云盘）或未设父窗口的模态对话框引发主窗口假死。
    fn spawn_file_picker<F>(&mut self, ctx: &egui::Context, target: FilePickTarget, picker: F)
    where
        F: FnOnce() -> Option<PathBuf> + Send + 'static,
    {
        if self.pending_file_pick.is_some() {
            self.set_toast("已有文件选择窗口打开，请先完成选择或取消");
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_clone = ctx.clone();
        self.pending_file_pick = Some((target, rx));
        std::thread::spawn(move || {
            let picked = picker();
            let _ = tx.send(picked);
            ctx_clone.request_repaint();
        });
    }

    fn poll_file_picker(&mut self, grid: DesktopIconGrid) {
        let Some((_, rx)) = &self.pending_file_pick else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(opt_path) => Some(opt_path),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
        };
        let Some((target, _)) = self.pending_file_pick.take() else {
            return;
        };
        let Some(Some(path)) = result else {
            return;
        };

        match target {
            FilePickTarget::ImportProgram => {
                self.add_dropped_file(&path, None, false, grid);
            }
            FilePickTarget::AddImageSticker => {
                self.add_dropped_file(&path, Some((0.5, 0.45)), false, grid);
            }
            FilePickTarget::SetWallpaper { scene_id } => {
                let ps = path.to_string_lossy().to_string();
                match probe_image_info(&ps) {
                    Ok((iw, ih)) => {
                        if self.config.active_scene_id == scene_id {
                            self.record_undo_snapshot();
                        }
                        if let Some(sc) = self.config.scenes.iter_mut().find(|s| s.id == scene_id) {
                            sc.switch_background_kind(BackgroundKind::Image);
                            if let BackgroundConfig::Image { path: bg_path, .. } = &mut sc.background
                            {
                                *bg_path = ps;
                            }
                            sc.sync_background_memory();
                        }
                        self.mark_changed(true);
                        self.set_toast(format!("已应用壁纸 ({iw}×{ih}) 并保存"));
                    }
                    Err(err) => {
                        self.set_toast(format!("壁纸无法读取：{err}"));
                    }
                }
            }
            FilePickTarget::ReplaceIconSource { scene_id, item_id } => {
                let ps = path.to_string_lossy().to_string();
                let new_name = extract_file_icon_rgba(&ps)
                    .map(|(_, _, _, name)| name)
                    .unwrap_or_else(|| resolve_desktop_display_name(&ps, None));
                if self.config.active_scene_id == scene_id {
                    self.record_undo_snapshot();
                }
                if let Some(sc) = self.config.scenes.iter_mut().find(|s| s.id == scene_id) {
                    if let Some(it) = sc.items.iter_mut().find(|i| i.id == item_id) {
                        if let ItemKind::FakeIcon { label, icon, .. } = &mut it.kind {
                            *label = new_name.clone();
                            *icon = IconSource::FilePath { path: ps };
                        }
                    }
                }
                self.mark_changed(true);
                self.set_toast(format!("已提取「{new_name}」原生图标"));
            }
            FilePickTarget::ReplaceStickerImage { scene_id, item_id } => {
                let ps = path.to_string_lossy().to_string();
                match probe_image_info(&ps) {
                    Ok((iw, ih)) => {
                        if self.config.active_scene_id == scene_id {
                            self.record_undo_snapshot();
                        }
                        if let Some(sc) = self.config.scenes.iter_mut().find(|s| s.id == scene_id) {
                            if let Some(it) = sc.items.iter_mut().find(|i| i.id == item_id) {
                                if let ItemKind::ImageSticker { path: sp, .. } = &mut it.kind {
                                    *sp = ps;
                                }
                            }
                        }
                        self.mark_changed(true);
                        self.set_toast(format!("已更换贴图 ({iw}×{ih})"));
                    }
                    Err(err) => {
                        self.set_toast(format!("贴图无法读取：{err}"));
                    }
                }
            }
            FilePickTarget::ImportScenePreset => match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let existing_ids: Vec<String> =
                        self.config.scenes.iter().map(|s| s.id.clone()).collect();
                    match ScenePreset::import_json(
                        &text,
                        &mut || self.config.alloc_id(),
                        &existing_ids,
                    ) {
                        Ok(sc) => {
                            let new_id = sc.id.clone();
                            let new_name = sc.name.clone();
                            self.config.scenes.push(sc);
                            self.config.active_scene_id = new_id;
                            self.selected_item_id = None;
                            self.renaming_scene = false;
                            self.scroll_to_active_scene = true;
                            self.history.clear();
                            self.mark_changed(true);
                            self.set_toast(format!("已导入假桌面方案「{new_name}」"));
                        }
                        Err(e) => self.set_toast(format!("导入方案失败：{e}")),
                    }
                }
                Err(e) => self.set_toast(format!("无法读取方案文件：{e}")),
            },
            FilePickTarget::ExportScenePreset { scene } => match scene.export_json() {
                Ok(json) => match std::fs::write(&path, json) {
                    Ok(()) => self.set_toast(format!(
                        "已导出方案至 {}",
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("方案文件")
                    )),
                    Err(e) => self.set_toast(format!("导出方案写入失败：{e}")),
                },
                Err(e) => self.set_toast(format!("序列化方案失败：{e}")),
            },
            FilePickTarget::ExportDesktopPng {
                scene,
                width,
                height,
            } => {
                let pm = self.preview_renderer.render_scene(&scene, width, height);
                let rgba = DesktopRenderer::pixmap_to_rgba(&pm);
                if let Some(img) = image::RgbaImage::from_raw(width, height, rgba) {
                    match img.save(&path) {
                        Ok(()) => self.set_toast(format!("已导出 {width}×{height} 高清假桌面 PNG")),
                        Err(e) => self.set_toast(format!("导出 PNG 失败：{e}")),
                    }
                } else {
                    self.set_toast("生成 PNG 缓冲失败");
                }
            }
        }
    }

    fn sync_window_theme_and_hwnd(&mut self, ctx: &egui::Context) {
        if self.editor_hwnd == 0 {
            if let Some(h) = find_editor_hwnd() {
                self.editor_hwnd = h;
                self.engine.bind_ui(h, ctx.clone());
            }
        }
        if self.applied_theme != Some(self.config.ui_theme) {
            apply_egui_theme(ctx, self.config.ui_theme);
            self.applied_theme = Some(self.config.ui_theme);
        }
        if self.editor_hwnd != 0 && self.applied_titlebar_theme != Some(self.config.ui_theme) {
            apply_window_titlebar_theme(
                self.editor_hwnd,
                self.config.ui_theme == UiTheme::Dark,
            );
            self.applied_titlebar_theme = Some(self.config.ui_theme);
        }
        let now_visible = self.editor_hwnd != 0 && is_window_visible(self.editor_hwnd);
        if self.editor_hwnd != 0 && self.ui_shot_path.is_none() && now_visible {
            let became_visible = !self.editor_was_visible;
            let need_apply =
                self.applied_editor_affinity != Some(self.config.exclude_editor_from_capture)
                    || (became_visible && self.config.exclude_editor_from_capture)
                    || (self.affinity_refresh_frames > 0
                        && self.config.exclude_editor_from_capture);
            if need_apply {
                set_window_capture_excluded(
                    self.editor_hwnd,
                    self.config.exclude_editor_from_capture,
                );
                self.applied_editor_affinity = Some(self.config.exclude_editor_from_capture);
            }
            if self.affinity_refresh_frames > 0 {
                self.affinity_refresh_frames -= 1;
                ctx.request_repaint();
            }
        }
        self.editor_was_visible = now_visible;
    }

    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        for ev in self.engine.poll_tray_events() {
            match ev {
                TrayEvent::ShowEditor => {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    bring_editor_to_foreground_on_ui_thread(self.editor_hwnd);
                    self.editor_was_visible = false;
                    self.affinity_refresh_frames = 4;
                    ctx.request_repaint();
                }
                TrayEvent::SetEnabled(en) => {
                    self.config.enabled = en;
                    self.save_config_now();
                    self.set_toast(if self.config.enabled {
                        "已开启录屏隐身假桌面"
                    } else {
                        "已暂停隐身假桌面"
                    });
                }
                TrayEvent::SetLocalViewMode(mode) => {
                    self.config.local_view_mode = mode;
                    self.save_config_now();
                }
                TrayEvent::SwitchScene(id) => {
                    if self.config.switch_scene(&id) {
                        self.selected_item_id = None;
                        self.history.clear();
                        self.preview_dirty = true;
                        let name = self.config.active_scene().name.clone();
                        self.save_config_now();
                        self.set_toast(format!("已切换至方案「{name}」"));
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

    fn current_icon_grid(&mut self, monitors: &[MonitorInfo], grid_px: (i32, i32)) -> DesktopIconGrid {
        if let Some(m) = self.current_monitor(monitors) {
            DesktopIconGrid::from_monitor(
                m.width,
                m.height,
                m.work_left,
                m.work_top,
                m.work_width,
                m.work_height,
                m.left,
                m.top,
                grid_px,
            )
        } else {
            DesktopIconGrid::from_monitor(1920, 1080, 0, 0, 1920, 1032, 0, 0, grid_px)
        }
    }

    fn refresh_preview_texture(&mut self, ctx: &egui::Context, aspect: f32) {
        let has_clock = self
            .config
            .active_scene()
            .items
            .iter()
            .any(|it| it.visible && matches!(it.kind, ItemKind::ClockWidget { .. }));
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
        self.record_undo_snapshot();
        let id = self.config.alloc_id();
        item.id = id;
        self.config.active_scene_mut().items.push(item);
        self.selected_item_id = Some(id);
        self.mark_changed(true);
    }

    fn add_dropped_file(
        &mut self,
        path: &Path,
        norm_pos: Option<(f32, f32)>,
        as_wallpaper: bool,
        grid: DesktopIconGrid,
    ) {
        let path_str = path.to_string_lossy().to_string();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let is_image = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp");

        if is_image && as_wallpaper {
            if let Err(err) = probe_image_info(&path_str) {
                self.set_toast(format!("壁纸加载失败：{err}"));
                return;
            }
            self.record_undo_snapshot();
            let sc = self.config.active_scene_mut();
            sc.switch_background_kind(BackgroundKind::Image);
            if let BackgroundConfig::Image { path, .. } = &mut sc.background {
                *path = path_str;
            }
            sc.sync_background_memory();
            self.selected_item_id = None;
            self.mark_changed(true);
            self.set_toast("已将拖入图片设为假桌面壁纸并保存");
            return;
        }

        if is_image {
            let (norm_x, norm_y) = norm_pos.unwrap_or((0.5, 0.45));
            let (mut w, mut h) = (0.18f32, 0.22f32);
            if let Ok((iw, ih)) = probe_image_info(&path_str) {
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
            // 严格按 Windows 桌面真实名称（.lnk 绝不替换成目标 .exe 名称）+ 原生 48×48 高清图标
            let label = extract_file_icon_rgba(&path_str)
                .map(|(_, _, _, name)| name)
                .unwrap_or_else(|| resolve_desktop_display_name(&path_str, None));

            let slot = match norm_pos {
                Some((nx, ny)) => {
                    let target = grid.norm_to_slot(nx - grid.cell_w * 0.5, ny - grid.cell_h * 0.5);
                    grid.nearest_free_slot(&self.config.active_scene().items, target, None)
                }
                None => grid.first_free_slot(&self.config.active_scene().items),
            };
            let (gx, gy) = grid.slot_to_norm(slot.0, slot.1);

            self.add_item(DesktopItem {
                id: 0,
                x: gx,
                y: gy,
                w: grid.cell_w,
                h: grid.cell_h,
                opacity: 1.0,
                visible: true,
                locked: false,
                kind: ItemKind::FakeIcon {
                    label: label.clone(),
                    icon: IconSource::FilePath { path: path_str },
                    text_color: [244, 247, 252],
                },
            });
            self.set_toast(format!("已按桌面原名「{label}」自动对齐网格摆放"));
        }
    }

    fn delete_selected_item(&mut self) {
        if let Some(id) = self.selected_item_id.take() {
            self.record_undo_snapshot();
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
        let len = self.config.active_scene().items.len();
        if let Some(idx) = self
            .config
            .active_scene()
            .items
            .iter()
            .position(|it| it.id == id)
        {
            let target = (idx as i32 + delta).clamp(0, (len as i32) - 1) as usize;
            if target != idx {
                self.record_undo_snapshot();
                let items = &mut self.config.active_scene_mut().items;
                let el = items.remove(idx);
                items.insert(target, el);
                self.mark_changed(true);
            }
        }
    }

    // =========================================================================
    // 顶栏：含明暗主题一键切换按钮
    // =========================================================================
    fn draw_top_bar(&mut self, ctx: &egui::Context, monitors: &[MonitorInfo]) {
        let pal = self.palette();
        egui::TopBottomPanel::top("top_bar")
            .exact_height(56.0)
            .frame(
                Frame::new()
                    .fill(pal.bg_deepest)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    paint_brand_mark(ui, &pal, 26.0);
                    ui.label(
                        RichText::new("DeskCloak")
                            .size(15.5)
                            .strong()
                            .color(pal.text_primary),
                    );

                    top_divider(ui, &pal);

                    // 实况信号胶囊 + 物理拨动开关
                    let status_col = if self.config.enabled {
                        pal.positive
                    } else {
                        pal.text_muted
                    };
                    let status_txt = if self.config.enabled {
                        "隐身护航中"
                    } else {
                        "已暂停"
                    };

                    Frame::new()
                        .fill(pal.bg_card)
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin {
                            left: 10,
                            right: 6,
                            top: 4,
                            bottom: 4,
                        })
                        .stroke(Stroke::new(1.0_f32, pal.border_subtle))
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
                                            pal.text_primary
                                        } else {
                                            pal.text_secondary
                                        }),
                                );
                                if toggle_switch(ui, &pal, &mut self.config.enabled, pal.positive)
                                    .changed()
                                {
                                    self.mark_changed(true);
                                }
                            });
                        });

                    top_divider(ui, &pal);

                    ui.label(RichText::new("本机所见").size(12.5).color(pal.text_secondary));
                    if segmented_control(
                        ui,
                        &pal,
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

                    // 右侧主操作与主题/托盘/退出按钮
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        if icon_button(
                            ui,
                            &pal,
                            Icon::Power,
                            30.0,
                            pal.text_secondary,
                            pal.danger,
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
                            &pal,
                            Icon::MinimizeTray,
                            30.0,
                            pal.text_secondary,
                            pal.text_primary,
                            "隐藏到系统托盘（假桌面在后台零开销持续运行）",
                        )
                        .clicked()
                        {
                            self.editor_was_visible = false;
                            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        }

                        // 一键切换明暗主题按钮
                        let (theme_ic, theme_tip) = match self.config.ui_theme {
                            UiTheme::Light => (Icon::Moon, "切换到深色主题"),
                            UiTheme::Dark => (Icon::Sun, "切换到浅色主题"),
                        };
                        if icon_button(
                            ui,
                            &pal,
                            theme_ic,
                            30.0,
                            pal.text_secondary,
                            pal.text_primary,
                            theme_tip,
                        )
                        .clicked()
                        {
                            self.config.ui_theme = match self.config.ui_theme {
                                UiTheme::Light => UiTheme::Dark,
                                UiTheme::Dark => UiTheme::Light,
                            };
                            self.save_config_now();
                        }

                        // 系统兼容、热键、方案分享与通用投影诊断面板入口
                        let diag_active = self.show_compat_modal || self.show_projection_viewport;
                        if icon_button(
                            ui,
                            &pal,
                            Icon::Shield,
                            30.0,
                            if diag_active {
                                pal.accent
                            } else {
                                pal.text_secondary
                            },
                            pal.text_primary,
                            "系统兼容与诊断 · 独立投影模式 · 方案导入导出",
                        )
                        .clicked()
                        {
                            self.show_compat_modal = !self.show_compat_modal;
                        }

                        ui.add_space(2.0);

                        if primary_button(ui, &pal, Some(Icon::Camera), "验证录屏视角", 32.0)
                            .on_hover_text("按 OBS 同原理实拍屏幕，亲眼确认录屏画面只含干净假桌面")
                            .clicked()
                        {
                            self.trigger_verify_capture(ctx, monitors);
                        }

                        top_divider(ui, &pal);

                        if toggle_switch(
                            ui,
                            &pal,
                            &mut self.config.exclude_editor_from_capture,
                            pal.accent,
                        )
                        .on_hover_text("开启后，录屏中途打开控制台调整假桌面也不会被 OBS 拍到")
                        .changed()
                        {
                            self.push_to_engine_now();
                            self.save_config_now();
                        }
                        ui.label(
                            RichText::new("控制台隐身")
                                .size(12.5)
                                .color(pal.text_secondary),
                        );
                    });
                });
            });
    }

    // =========================================================================
    // 左侧栏：方案 + 摆件工具箱 + 图层树
    // =========================================================================
    fn draw_left_panel(&mut self, ctx: &egui::Context, grid: DesktopIconGrid) {
        let pal = self.palette();
        egui::SidePanel::left("left_panel")
            .exact_width(256.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(pal.bg_panel)
                    .inner_margin(Margin::same(14))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                // 区块 1：假桌面方案
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("假桌面方案")
                            .size(13.0)
                            .strong()
                            .color(pal.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if icon_button(
                            ui,
                            &pal,
                            Icon::Plus,
                            24.0,
                            pal.text_secondary,
                            pal.text_primary,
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
                            let mut sc = ScenePreset {
                                id: id.clone(),
                                name: format!("自定义方案 {idx}"),
                                background: BackgroundConfig::default(),
                                bg_memory: Default::default(),
                                items: Vec::new(),
                            };
                            sc.sync_background_memory();
                            self.config.scenes.push(sc);
                            self.config.active_scene_id = id;
                            self.selected_item_id = None;
                            self.history.clear();
                            self.last_inspector_edit_at = None;
                            // 自动弹出顶部完整命名框并把新方案滚进列表可视区
                            self.renaming_scene = true;
                            self.focus_rename_box = true;
                            self.scroll_to_active_scene = true;
                            self.mark_changed(true);
                        }
                        if icon_button(
                            ui,
                            &pal,
                            Icon::Copy,
                            24.0,
                            pal.text_secondary,
                            pal.text_primary,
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
                            self.renaming_scene = false;
                            self.history.clear();
                            self.last_inspector_edit_at = None;
                            self.scroll_to_active_scene = true;
                            self.mark_changed(true);
                        }
                        if icon_button(
                            ui,
                            &pal,
                            Icon::Edit,
                            24.0,
                            pal.text_secondary,
                            pal.text_primary,
                            "重命名当前方案",
                        )
                        .clicked()
                        {
                            self.renaming_scene = !self.renaming_scene;
                            if self.renaming_scene {
                                self.focus_rename_box = true;
                            }
                        }
                    });
                });

                // 独立的重命名输入区：位于滚动列表上方，完整撑满宽度，绝不被裁剪！
                if self.renaming_scene {
                    Frame::new()
                        .fill(pal.bg_card)
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(6))
                        .stroke(Stroke::new(1.0_f32, pal.accent))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let edit_w = (ui.available_width() - 56.0).max(110.0);
                                let resp = ui.add(
                                    egui::TextEdit::singleline(
                                        &mut self.config.active_scene_mut().name,
                                    )
                                    .desired_width(edit_w)
                                    .hint_text("输入方案名称"),
                                );
                                if self.focus_rename_box {
                                    resp.request_focus();
                                    self.focus_rename_box = false;
                                }
                                if resp.changed() {
                                    self.config_save_pending = true;
                                }
                                let enter_hit = resp.has_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let esc_hit = resp.has_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Escape));
                                if secondary_button(ui, &pal, "确定", Some(48.0), 26.0).clicked()
                                    || enter_hit
                                    || esc_hit
                                {
                                    if self.config.active_scene().name.trim().is_empty() {
                                        self.config.active_scene_mut().name = "未命名方案".into();
                                    }
                                    self.renaming_scene = false;
                                    self.mark_changed(true);
                                }
                            });
                        });
                }

                let mut switch_to: Option<String> = None;
                let mut delete_scene_id: Option<String> = None;
                let scene_count = self.config.scenes.len();
                let active_id = self.config.active_scene_id.clone();
                let need_scroll = self.scroll_to_active_scene;

                egui::ScrollArea::vertical()
                    .id_salt("scenes_scroll")
                    .max_height(164.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for sc in &self.config.scenes {
                            let is_active = sc.id == active_id;
                            let avail_w = ui.available_width();
                            let (row_rect, _) =
                                ui.allocate_exact_size(Vec2::new(avail_w, 34.0), Sense::hover());
                            if is_active && need_scroll {
                                ui.scroll_to_rect(row_rect, Some(egui::Align::Center));
                                self.scroll_to_active_scene = false;
                            }
                            let hovered = ui.rect_contains_pointer(row_rect);

                            // 物理拆分：左侧方案切换热区 & 右侧删除热区，绝不重叠冲突
                            let show_del = scene_count > 1 && hovered;
                            let del_rect = Rect::from_min_size(
                                Pos2::new(row_rect.right() - 28.0, row_rect.top() + 4.5),
                                Vec2::splat(24.0),
                            );
                            let select_rect = if show_del {
                                Rect::from_min_max(
                                    row_rect.min,
                                    Pos2::new(del_rect.left() - 2.0, row_rect.bottom()),
                                )
                            } else {
                                row_rect
                            };

                            let sel_resp = ui.interact(
                                select_rect,
                                egui::Id::new(("select_scene_row", &sc.id)),
                                Sense::click(),
                            );

                            let bg = if is_active {
                                pal.bg_card
                            } else if hovered {
                                pal.row_hover_tint
                            } else {
                                Color32::TRANSPARENT
                            };
                            let p = ui.painter();
                            p.rect_filled(row_rect, CornerRadius::same(7), bg);
                            if is_active {
                                p.rect_stroke(
                                    row_rect,
                                    CornerRadius::same(7),
                                    Stroke::new(1.0_f32, pal.border_strong),
                                    StrokeKind::Inside,
                                );
                                p.rect_filled(
                                    Rect::from_min_size(
                                        Pos2::new(row_rect.left() + 1.5, row_rect.top() + 7.5),
                                        Vec2::new(2.8, 18.0),
                                    ),
                                    CornerRadius::same(2),
                                    pal.accent,
                                );
                            }

                            p.text(
                                Pos2::new(row_rect.left() + 13.0, row_rect.center().y),
                                Align2::LEFT_CENTER,
                                &sc.name,
                                FontId::proportional(13.0),
                                if is_active {
                                    pal.text_primary
                                } else {
                                    pal.text_secondary
                                },
                            );

                            if sel_resp.clicked() && !is_active {
                                switch_to = Some(sc.id.clone());
                            }

                            if show_del {
                                let del_resp = ui
                                    .interact(
                                        del_rect,
                                        egui::Id::new(("del_scene", &sc.id)),
                                        Sense::click(),
                                    )
                                    .on_hover_text("删除方案");
                                if del_resp.hovered() {
                                    ui.painter().rect_filled(
                                        del_rect,
                                        CornerRadius::same(5),
                                        pal.bg_hover,
                                    );
                                }
                                paint_icon(
                                    ui.painter(),
                                    del_rect.shrink(4.0),
                                    Icon::Trash,
                                    if del_resp.hovered() {
                                        pal.danger
                                    } else {
                                        pal.text_secondary
                                    },
                                );
                                if del_resp.clicked() {
                                    delete_scene_id = Some(sc.id.clone());
                                }
                            }
                        }
                    });

                if let Some(id) = switch_to {
                    if self.config.switch_scene(&id) {
                        self.selected_item_id = None;
                        self.renaming_scene = false;
                        self.history.clear();
                        self.last_inspector_edit_at = None;
                        let name = self.config.active_scene().name.clone();
                        self.mark_changed(true);
                        self.set_toast(format!("已切换至方案「{name}」"));
                    }
                }
                if let Some(del_id) = delete_scene_id {
                    self.config.scenes.retain(|s| s.id != del_id);
                    if self.config.active_scene_id == del_id {
                        self.config.active_scene_id = self.config.scenes[0].id.clone();
                    }
                    self.selected_item_id = None;
                    self.history.clear();
                    self.last_inspector_edit_at = None;
                    self.mark_changed(true);
                }

                hairline_h(ui, &pal);

                // 区块 2：添加摆件
                ui.label(
                    RichText::new("添加摆件")
                        .size(13.0)
                        .strong()
                        .color(pal.text_secondary),
                );

                let tile_w = 110.0;
                egui::Grid::new("add_items_grid")
                    .num_columns(2)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        if tool_tile_button(ui, &pal, Icon::Folder, "假图标", tile_w).clicked() {
                            let (col, row) =
                                grid.first_free_slot(&self.config.active_scene().items);
                            let (gx, gy) = grid.slot_to_norm(col, row);
                            self.add_item(DesktopItem {
                                id: 0,
                                x: gx,
                                y: gy,
                                w: grid.cell_w,
                                h: grid.cell_h,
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
                        if tool_tile_button(ui, &pal, Icon::AppWindow, "导入程序", tile_w)
                            .on_hover_text("从桌面选择 .lnk 快捷方式或 .exe（严格保留桌面原名与原生高清图标）")
                            .clicked()
                        {
                            self.spawn_file_picker(ctx, FilePickTarget::ImportProgram, || {
                                pick_shortcut_or_program_file(0)
                            });
                        }
                        ui.end_row();

                        if tool_tile_button(ui, &pal, Icon::Image, "图片贴纸", tile_w).clicked() {
                            self.spawn_file_picker(ctx, FilePickTarget::AddImageSticker, || {
                                rfd::FileDialog::new()
                                    .set_title("选择图片或透明 PNG Logo")
                                    .add_filter("图片文件", &["png", "jpg", "jpeg", "webp", "bmp"])
                                    .pick_file()
                            });
                        }
                        if tool_tile_button(ui, &pal, Icon::Type, "文字便签", tile_w).clicked() {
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

                        if tool_tile_button(ui, &pal, Icon::Clock, "实时时钟", tile_w).clicked() {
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
                        if tool_tile_button(ui, &pal, Icon::Layout, "分区底板", tile_w).clicked() {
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

                hairline_h(ui, &pal);

                // 区块 3：画布图层
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("画布图层")
                            .size(13.0)
                            .strong()
                            .color(pal.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cnt = self.config.active_scene().items.len();
                        ui.label(
                            RichText::new(format!("{cnt}"))
                                .size(12.0)
                                .monospace()
                                .color(pal.text_muted),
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
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("点击上方添加摆件，或直接把图片/程序拖进画布")
                                .size(11.5)
                                .color(pal.text_muted),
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
                                let (row_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(avail_w, 34.0),
                                    Sense::hover(),
                                );
                                let hovered = ui.rect_contains_pointer(row_rect);
                                let show_actions = hovered || selected;

                                // 物理拆分：左侧图层选中区 & 右侧操作按钮区，杜绝点击重叠抢占
                                let actions_w = 96.0;
                                let select_rect = if show_actions {
                                    Rect::from_min_max(
                                        row_rect.min,
                                        Pos2::new((row_rect.right() - actions_w).max(row_rect.left() + 40.0), row_rect.bottom()),
                                    )
                                } else {
                                    row_rect
                                };
                                let sel_resp = ui.interact(
                                    select_rect,
                                    egui::Id::new(("select_layer_row", id)),
                                    Sense::click(),
                                );

                                let bg = if selected {
                                    pal.bg_card
                                } else if hovered {
                                    pal.row_hover_tint
                                } else {
                                    Color32::TRANSPARENT
                                };
                                let p = ui.painter();
                                p.rect_filled(row_rect, CornerRadius::same(7), bg);
                                if selected {
                                    p.rect_stroke(
                                        row_rect,
                                        CornerRadius::same(7),
                                        Stroke::new(1.2_f32, pal.accent),
                                        StrokeKind::Inside,
                                    );
                                }

                                let ic_rect = Rect::from_min_size(
                                    Pos2::new(row_rect.left() + 8.0, row_rect.center().y - 7.5),
                                    Vec2::splat(15.0),
                                );
                                paint_icon(
                                    p,
                                    ic_rect,
                                    kind_ic,
                                    if !visible {
                                        pal.text_muted
                                    } else if selected {
                                        pal.accent
                                    } else {
                                        pal.text_secondary
                                    },
                                );

                                let text_right_margin = if show_actions { actions_w } else { 22.0 };
                                let max_chars = ((avail_w - 30.0 - text_right_margin) / 11.8)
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
                                    FontId::proportional(13.0),
                                    if visible {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    },
                                );

                                if locked && !show_actions {
                                    let lr = Rect::from_min_size(
                                        Pos2::new(row_rect.right() - 22.0, row_rect.center().y - 6.0),
                                        Vec2::splat(12.0),
                                    );
                                    paint_icon(p, lr, Icon::Lock, pal.text_secondary);
                                }

                                if sel_resp.clicked() {
                                    select_id = Some(id);
                                }

                                if show_actions {
                                    let btn_sz = 22.0;
                                    let cy = row_rect.center().y - btn_sz * 0.5;
                                    let actions = [
                                        (0, if visible { Icon::Eye } else { Icon::EyeOff }, "显示/隐藏", pal.text_primary),
                                        (1, Icon::ArrowUp, "上移图层", pal.text_primary),
                                        (2, Icon::ArrowDown, "下移图层", pal.text_primary),
                                        (3, Icon::Trash, "删除图层", pal.danger),
                                    ];
                                    for (idx, a_ic, tip, hover_col) in actions {
                                        let bx = row_rect.right() - 6.0 - (4 - idx) as f32 * (btn_sz + 1.0);
                                        let br = Rect::from_min_size(Pos2::new(bx, cy), Vec2::splat(btn_sz));
                                        let bresp = ui
                                            .interact(br, egui::Id::new(("layer_act", id, idx)), Sense::click())
                                            .on_hover_text(tip);
                                        if bresp.hovered() {
                                            ui.painter().rect_filled(br, CornerRadius::same(5), pal.bg_hover);
                                        }
                                        paint_icon(
                                            ui.painter(),
                                            br.shrink(3.5),
                                            a_ic,
                                            if bresp.hovered() {
                                                hover_col
                                            } else {
                                                pal.text_secondary
                                            },
                                        );
                                        if bresp.clicked() {
                                            match idx {
                                                0 => toggle_vis = Some(id),
                                                1 => move_req = Some((id, 1)),
                                                2 => move_req = Some((id, -1)),
                                                3 => del_id = Some(id),
                                                _ => {}
                                            }
                                        }
                                    }
                                }
                            }
                        });
                }

                if let Some(id) = select_id {
                    self.selected_item_id = Some(id);
                }
                if let Some(id) = toggle_vis {
                    self.record_undo_snapshot();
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
                    self.record_undo_snapshot();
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
    // 右侧栏：分组卡片属性检视器
    // =========================================================================
    fn draw_right_inspector(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        egui::SidePanel::right("right_panel")
            .exact_width(296.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(pal.bg_panel)
                    .inner_margin(Margin::same(14))
                    .stroke(Stroke::new(1.0_f32, pal.border_subtle)),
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
                            self.draw_item_inspector(ui, &pal, sel_id);
                            return;
                        } else {
                            self.selected_item_id = None;
                        }
                    }
                    self.draw_background_inspector(ui, &pal);
                });
            });
    }

    fn draw_background_inspector(&mut self, ui: &mut Ui, pal: &ThemePalette) {
        let before_scene = self.config.active_scene().clone();
        ui.label(
            RichText::new("壁纸与背景")
                .size(14.5)
                .strong()
                .color(pal.text_primary),
        );
        ui.label(
            RichText::new("点选画布中的摆件可编辑其属性，点击空白处返回此处。")
                .size(12.0)
                .color(pal.text_muted),
        );

        let mut cur_kind = self.config.active_scene().background.kind();
        if segmented_control(
            ui,
            pal,
            &mut cur_kind,
            &[
                (BackgroundKind::Gradient, "质感渐变", "双色平滑渐变壁纸"),
                (BackgroundKind::Image, "本地图片", "自定义壁纸图片，支持虚化与压暗"),
                (BackgroundKind::Solid, "纯色", "极简纯色桌面"),
            ],
            32.0,
        ) {
            self.history.record(before_scene.clone());
            self.config.active_scene_mut().switch_background_kind(cur_kind);
            self.mark_changed(true);
        }

        let mut changed = false;
        let mut req_pick_wallpaper = false;

        match &mut self.config.active_scene_mut().background {
            BackgroundConfig::Solid { color } => {
                inspector_card(ui, pal, "颜色设置", |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("背景色").size(12.5).color(pal.text_secondary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= color_rgb_picker(ui, color);
                        });
                    });
                    ui.add_space(10.0);
                    ui.label(RichText::new("预设纯色").size(12.0).color(pal.text_muted));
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
                                if gradient_swatch_card(ui, pal, name, *c, *c, *color == *c, 118.0)
                                    .clicked()
                                {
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
                inspector_card(ui, pal, "配色方案", |ui| {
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
                                if gradient_swatch_card(ui, pal, name, *c1, *c2, sel, 118.0)
                                    .clicked()
                                {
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

                inspector_card(ui, pal, "自定义微调", |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("左上色").size(12.5).color(pal.text_secondary));
                        changed |= color_rgb_picker(ui, top_left);
                        ui.add_space(12.0);
                        ui.label(RichText::new("右下色").size(12.5).color(pal.text_secondary));
                        changed |= color_rgb_picker(ui, bottom_right);
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("叠加精致暗纹网格")
                                .size(12.5)
                                .color(pal.text_secondary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            changed |= toggle_switch(ui, pal, subtle_grid, pal.accent).changed();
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
                inspector_card(ui, pal, "壁纸文件", |ui| {
                    if secondary_button(ui, pal, "选择本地图片壁纸...", Some(242.0), 32.0).clicked()
                    {
                        req_pick_wallpaper = true;
                    }
                    if !path.is_empty() {
                        ui.add_space(6.0);
                        let fname = Path::new(path.as_str())
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(path.as_str());
                        let exists = Path::new(path.as_str()).exists();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(fname)
                                    .size(12.0)
                                    .color(if exists { pal.text_primary } else { pal.danger }),
                            )
                            .on_hover_text(path.as_str());
                            if !exists {
                                ui.label(RichText::new("（文件不存在）").size(11.5).color(pal.danger));
                            }
                        });
                    }
                    ui.add_space(8.0);
                    changed |= segmented_control(
                        ui,
                        pal,
                        fit,
                        &[
                            (WallpaperFit::Cover, "铺满裁剪", ""),
                            (WallpaperFit::Contain, "完整适应", ""),
                            (WallpaperFit::Stretch, "拉伸", ""),
                        ],
                        28.0,
                    );
                });

                inspector_card(ui, pal, "氛围调节", |ui| {
                    changed |= custom_slider(ui, pal, "画面压暗", darken, 0.0..=0.75, |v| {
                        format!("{}%", (v * 100.0).round() as i32)
                    });
                    ui.add_space(6.0);
                    changed |= custom_slider(ui, pal, "背景虚化", blur, 0.0..=12.0, |v| {
                        format!("{v:.1}px")
                    });
                });
            }
        }

        if changed {
            self.record_inspector_before_snapshot(before_scene);
            self.mark_changed(true);
        }
        if req_pick_wallpaper {
            let scene_id = self.config.active_scene_id.clone();
            let ctx = ui.ctx().clone();
            self.spawn_file_picker(&ctx, FilePickTarget::SetWallpaper { scene_id }, || {
                rfd::FileDialog::new()
                    .set_title("选择假桌面壁纸图片")
                    .add_filter("图片", &["png", "jpg", "jpeg", "webp", "bmp"])
                    .pick_file()
            });
        }
    }

    fn draw_item_inspector(&mut self, ui: &mut Ui, pal: &ThemePalette, sel_id: u64) {
        let before_scene = self.config.active_scene().clone();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("摆件属性")
                    .size(14.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, pal, "返回背景", Some(74.0), 26.0).clicked() {
                    self.selected_item_id = None;
                }
            });
        });

        let mut changed = false;
        let mut req_delete = false;
        let mut req_dup = false;
        let mut req_layer: Option<i32> = None;
        let mut req_pick_icon_file = false;
        let mut req_pick_sticker_file = false;

        if let Some(item) = self
            .config
            .active_scene_mut()
            .items
            .iter_mut()
            .find(|it| it.id == sel_id)
        {
            inspector_card(ui, pal, "操作与状态", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if icon_button(
                        ui,
                        pal,
                        Icon::Copy,
                        28.0,
                        pal.text_secondary,
                        pal.text_primary,
                        "复制摆件 (Ctrl+D)",
                    )
                    .clicked()
                    {
                        req_dup = true;
                    }
                    if icon_button(
                        ui,
                        pal,
                        Icon::ArrowUp,
                        28.0,
                        pal.text_secondary,
                        pal.text_primary,
                        "上移一层",
                    )
                    .clicked()
                    {
                        req_layer = Some(1);
                    }
                    if icon_button(
                        ui,
                        pal,
                        Icon::ArrowDown,
                        28.0,
                        pal.text_secondary,
                        pal.text_primary,
                        "下移一层",
                    )
                    .clicked()
                    {
                        req_layer = Some(-1);
                    }
                    if icon_button(
                        ui,
                        pal,
                        if item.visible { Icon::Eye } else { Icon::EyeOff },
                        28.0,
                        if item.visible { pal.text_primary } else { pal.text_muted },
                        pal.text_primary,
                        "显示或隐藏",
                    )
                    .clicked()
                    {
                        item.visible = !item.visible;
                        changed = true;
                    }
                    if icon_button(
                        ui,
                        pal,
                        if item.locked { Icon::Lock } else { Icon::Unlock },
                        28.0,
                        if item.locked { pal.accent } else { pal.text_secondary },
                        pal.text_primary,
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
                            pal,
                            Icon::Trash,
                            28.0,
                            pal.text_secondary,
                            pal.danger,
                            "删除摆件 (Delete)",
                        )
                        .clicked()
                        {
                            req_delete = true;
                        }
                    });
                });

                ui.add_space(10.0);
                changed |= custom_slider(ui, pal, "不透明度", &mut item.opacity, 0.1..=1.0, |v| {
                    format!("{}%", (v * 100.0).round() as i32)
                });
            });

            match &mut item.kind {
                ItemKind::FakeIcon {
                    label,
                    icon,
                    text_color,
                } => {
                    inspector_card(ui, pal, "图标内容", |ui| {
                        ui.label(RichText::new("显示名称").size(12.0).color(pal.text_secondary));
                        ui.add_space(4.0);
                        changed |= ui
                            .add(egui::TextEdit::singleline(label).desired_width(240.0))
                            .changed();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("文字颜色").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgb_picker(ui, text_color);
                            });
                        });
                    });

                    inspector_card(ui, pal, "图标样式", |ui| {
                        egui::Grid::new("builtin_icons_grid")
                            .num_columns(2)
                            .spacing([6.0, 6.0])
                            .show(ui, |ui| {
                                for (i, bi) in BuiltinIcon::ALL.iter().enumerate() {
                                    let is_sel = matches!(icon, IconSource::Builtin { icon: cur } if cur == bi);
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::new(118.0, 29.0), Sense::click());
                                    let bg = if is_sel {
                                        pal.bg_active
                                    } else if resp.hovered() {
                                        pal.bg_hover
                                    } else {
                                        pal.bg_raised
                                    };
                                    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::same(6),
                                        Stroke::new(
                                            1.0_f32,
                                            if is_sel { pal.accent } else { pal.border_subtle },
                                        ),
                                        StrokeKind::Inside,
                                    );
                                    ui.painter().text(
                                        rect.center(),
                                        Align2::CENTER_CENTER,
                                        bi.label_zh(),
                                        FontId::proportional(12.5),
                                        if is_sel { pal.text_primary } else { pal.text_secondary },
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
                        if secondary_button(ui, pal, "从 .lnk / .exe / 图片提取...", Some(242.0), 30.0)
                            .clicked()
                        {
                            req_pick_icon_file = true;
                        }
                    });
                }

                ItemKind::ImageSticker {
                    path,
                    corner_radius,
                    shadow,
                } => {
                    inspector_card(ui, pal, "贴图外观", |ui| {
                        if secondary_button(ui, pal, "更换图片 / Logo...", Some(242.0), 30.0)
                            .clicked()
                        {
                            req_pick_sticker_file = true;
                        }
                        if !path.is_empty() {
                            ui.add_space(4.0);
                            let fname = Path::new(path.as_str())
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(path.as_str());
                            ui.label(RichText::new(fname).size(12.0).color(pal.text_muted));
                            ui.add_space(4.0);
                            if secondary_button(ui, pal, "恢复图片原始比例", Some(242.0), 26.0)
                                .clicked()
                            {
                                if let Ok((iw, ih)) = probe_image_info(path) {
                                    if iw > 0 && ih > 0 {
                                        let ratio = ih as f32 / iw as f32;
                                        item.h = (item.w * (16.0 / 9.0) * ratio).clamp(0.04, 0.9);
                                        changed = true;
                                    }
                                }
                            }
                        }
                        ui.add_space(8.0);
                        changed |= custom_slider(ui, pal, "圆角半径", corner_radius, 0.0..=64.0, |v| {
                            format!("{:.0}px", v)
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("柔和投影").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, pal, shadow, pal.accent).changed();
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
                    inspector_card(ui, pal, "文本内容", |ui| {
                        ui.label(
                            RichText::new("标题（留空则仅显示正文）")
                                .size(12.0)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        changed |= ui
                            .add(egui::TextEdit::singleline(title).desired_width(240.0))
                            .changed();
                        ui.add_space(8.0);
                        ui.label(RichText::new("正文内容").size(12.0).color(pal.text_secondary));
                        ui.add_space(4.0);
                        changed |= ui
                            .add(
                                egui::TextEdit::multiline(body)
                                    .desired_rows(4)
                                    .desired_width(240.0),
                            )
                            .changed();
                    });

                    inspector_card(ui, pal, "排版与底板", |ui| {
                        changed |= custom_slider(ui, pal, "字号", font_size, 12.0..=56.0, |v| {
                            format!("{:.0}px", v)
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("文字颜色").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgb_picker(ui, text_color);
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("卡片底板").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, pal, show_background, pal.accent).changed();
                            });
                        });
                        if *show_background {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("底板色与透明度")
                                        .size(12.5)
                                        .color(pal.text_secondary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    changed |= color_rgba_picker(ui, bg_color);
                                });
                            });
                            ui.add_space(6.0);
                            changed |= custom_slider(ui, pal, "卡片圆角", corner_radius, 0.0..=36.0, |v| {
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
                    inspector_card(ui, pal, "时钟样式", |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("显示秒数").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, pal, show_seconds, pal.accent).changed();
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("显示日期与星期").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, pal, show_date, pal.accent).changed();
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("卡片底板").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= toggle_switch(ui, pal, show_background, pal.accent).changed();
                            });
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("文字颜色").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgb_picker(ui, text_color);
                            });
                        });
                        if *show_background {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("底板颜色").size(12.5).color(pal.text_secondary));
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
                    inspector_card(ui, pal, "分区设置", |ui| {
                        ui.label(RichText::new("分区标题").size(12.0).color(pal.text_secondary));
                        ui.add_space(4.0);
                        changed |= ui
                            .add(egui::TextEdit::singleline(title).desired_width(240.0))
                            .changed();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("标题色").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgb_picker(ui, title_color);
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("底板色").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgba_picker(ui, bg_color);
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("边框色").size(12.5).color(pal.text_secondary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                changed |= color_rgba_picker(ui, border_color);
                            });
                        });
                        ui.add_space(6.0);
                        changed |= custom_slider(ui, pal, "分区圆角", corner_radius, 0.0..=32.0, |v| {
                            format!("{:.0}px", v)
                        });
                    });
                }
            }

            inspector_card(ui, pal, "位置与尺寸", |ui| {
                let mut x_pct = item.x * 100.0;
                let mut y_pct = item.y * 100.0;
                let mut w_pct = item.w * 100.0;
                let mut h_pct = item.h * 100.0;
                if custom_slider(ui, pal, "水平位置 X", &mut x_pct, 0.0..=98.0, |v| format!("{v:.1}%")) {
                    item.x = x_pct / 100.0;
                    changed = true;
                }
                if custom_slider(ui, pal, "垂直位置 Y", &mut y_pct, 0.0..=98.0, |v| format!("{v:.1}%")) {
                    item.y = y_pct / 100.0;
                    changed = true;
                }
                if custom_slider(ui, pal, "宽度 W", &mut w_pct, 2.0..=100.0, |v| format!("{v:.1}%")) {
                    item.w = w_pct / 100.0;
                    changed = true;
                }
                if custom_slider(ui, pal, "高度 H", &mut h_pct, 3.0..=100.0, |v| format!("{v:.1}%")) {
                    item.h = h_pct / 100.0;
                    changed = true;
                }
            });
        }

        if changed {
            self.record_inspector_before_snapshot(before_scene);
            self.mark_changed(true);
        }
        if req_pick_icon_file {
            let scene_id = self.config.active_scene_id.clone();
            let ctx = ui.ctx().clone();
            self.spawn_file_picker(
                &ctx,
                FilePickTarget::ReplaceIconSource {
                    scene_id,
                    item_id: sel_id,
                },
                || pick_shortcut_or_program_file(0),
            );
        }
        if req_pick_sticker_file {
            let scene_id = self.config.active_scene_id.clone();
            let ctx = ui.ctx().clone();
            self.spawn_file_picker(
                &ctx,
                FilePickTarget::ReplaceStickerImage {
                    scene_id,
                    item_id: sel_id,
                },
                || {
                    rfd::FileDialog::new()
                        .set_title("选择贴图文件")
                        .add_filter("图片", &["png", "jpg", "jpeg", "webp", "bmp"])
                        .pick_file()
                },
            );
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
    // 中央工作台：录屏输出监视画布
    // =========================================================================
    fn draw_center_canvas(
        &mut self,
        ctx: &egui::Context,
        monitors: &[MonitorInfo],
        grid: DesktopIconGrid,
    ) {
        let pal = self.palette();
        let active_mon = self.current_monitor(monitors).cloned();
        let aspect = active_mon
            .as_ref()
            .map(|m| m.width as f32 / m.height.max(1) as f32)
            .unwrap_or(16.0 / 9.0);

        self.refresh_preview_texture(ctx, aspect);

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let res_str = active_mon
                        .as_ref()
                        .map(|m| format!("{}×{}", m.width, m.height))
                        .unwrap_or_else(|| "1920×1080".into());
                    ui.label(
                        RichText::new("假桌面画布")
                            .size(13.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.label(
                        RichText::new(res_str)
                            .size(12.0)
                            .monospace()
                            .color(pal.text_muted),
                    );

                    if monitors.len() > 1 {
                        top_divider(ui, &pal);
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
                            let mut mon_on = self.config.is_monitor_enabled(&mon.device_name);
                            if toggle_switch(ui, &pal, &mut mon_on, pal.positive).changed() {
                                self.config.set_monitor_enabled(&mon.device_name, mon_on);
                                self.mark_changed(true);
                            }
                            ui.label(RichText::new("护航此屏").size(12.0).color(pal.text_secondary));
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if toggle_switch(ui, &pal, &mut self.config.snap_to_grid, pal.accent)
                            .changed()
                        {
                            self.save_config_now();
                        }
                        ui.label(
                            RichText::new("网格吸附")
                                .size(12.0)
                                .color(pal.text_secondary),
                        );
                        top_divider(ui, &pal);
                        if secondary_button(ui, &pal, "整理图标", Some(64.0), 25.0)
                            .on_hover_text("按原生桌面顺序（从上到下纵向排满换列）自动排齐全部假图标")
                            .clicked()
                        {
                            self.record_undo_snapshot();
                            grid.auto_arrange_icons(&mut self.config.active_scene_mut().items);
                            self.mark_changed(true);
                            self.set_toast("已按原生桌面网格整齐排列图标");
                        }
                        top_divider(ui, &pal);
                        let can_redo = self.history.can_redo();
                        if icon_button_enabled(
                            ui,
                            &pal,
                            Icon::Redo,
                            24.0,
                            can_redo,
                            pal.text_secondary,
                            pal.text_primary,
                            "重做 (Ctrl+Y / Ctrl+Shift+Z)",
                        )
                        .clicked()
                            && can_redo
                        {
                            self.perform_redo();
                        }
                        let can_undo = self.history.can_undo();
                        if icon_button_enabled(
                            ui,
                            &pal,
                            Icon::Undo,
                            24.0,
                            can_undo,
                            pal.text_secondary,
                            pal.text_primary,
                            "撤销 (Ctrl+Z)",
                        )
                        .clicked()
                            && can_undo
                        {
                            self.perform_undo();
                        }
                    });
                });

                ui.add_space(12.0);

                let avail = ui.available_size();
                let bottom_reserve = 28.0;
                let work_h = (avail.y - bottom_reserve).max(180.0);
                let (work_rect, _) =
                    ui.allocate_exact_size(Vec2::new(avail.x, work_h), Sense::hover());

                let painter = ui.painter();
                draw_canvas_dot_grid(painter, work_rect, pal.dot_grid_color);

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

                // 物理监视器暗框 + 柔和中性投影（浅色背景下极有层次感）
                let shadow_alpha = if pal.is_dark { 110 } else { 42 };
                painter.rect_filled(
                    canvas_rect.expand(6.0).translate(Vec2::new(0.0, 8.0)),
                    CornerRadius::same(12),
                    Color32::from_rgba_unmultiplied(15, 23, 42, shadow_alpha),
                );
                painter.rect_filled(
                    canvas_rect.expand(4.0),
                    CornerRadius::same(10),
                    pal.monitor_bezel_fill,
                );
                painter.rect_stroke(
                    canvas_rect.expand(4.0),
                    CornerRadius::same(10),
                    Stroke::new(1.0_f32, pal.border_strong),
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

                if let Some(mon) = &active_mon {
                    draw_taskbar_guide(painter, canvas_rect, mon);
                }

                // 在监视器边框下方的空白区居中显示拖放提示，永不与顶栏或底栏重叠
                if work_rect.bottom() - canvas_rect.bottom() >= 34.0 {
                    painter.text(
                        Pos2::new(canvas_rect.center().x, canvas_rect.bottom() + 24.0),
                        Align2::CENTER_CENTER,
                        "支持直接拖入图片、.lnk 快捷方式或 .exe 到画布摆放 · 按住 Shift 拖图设为壁纸",
                        FontId::proportional(11.5),
                        pal.text_muted,
                    );
                }

                let resp = ui.interact(
                    canvas_rect,
                    egui::Id::new("fake_desktop_canvas_interact"),
                    Sense::click_and_drag(),
                );
                let handle_sz = 10.0;
                let pointer_pos = ctx.input(|i| i.pointer.interact_pos());

                if let Some(gx) = self.snap_guide_x {
                    let sx = canvas_rect.left() + gx * canvas_rect.width();
                    painter.line_segment(
                        [Pos2::new(sx, canvas_rect.top()), Pos2::new(sx, canvas_rect.bottom())],
                        Stroke::new(1.0_f32, pal.accent),
                    );
                }
                if let Some(gy) = self.snap_guide_y {
                    let sy = canvas_rect.top() + gy * canvas_rect.height();
                    painter.line_segment(
                        [Pos2::new(canvas_rect.left(), sy), Pos2::new(canvas_rect.right(), sy)],
                        Stroke::new(1.0_f32, pal.accent),
                    );
                }

                // 拖动假图标时浮现柔和的 Windows 原生桌面格子参考线 + 目标落格高亮预览
                if let Some((tc, tr)) = self.drag_target_slot {
                    let grid_line =
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 18));
                    for c in 0..=grid.cols {
                        let lx = canvas_rect.left()
                            + (grid.origin_x + c as f32 * grid.cell_w) * canvas_rect.width();
                        if lx <= canvas_rect.right() + 1.0 {
                            painter.line_segment(
                                [Pos2::new(lx, canvas_rect.top()), Pos2::new(lx, canvas_rect.bottom())],
                                grid_line,
                            );
                        }
                    }
                    for r in 0..=grid.rows {
                        let ly = canvas_rect.top()
                            + (grid.origin_y + r as f32 * grid.cell_h) * canvas_rect.height();
                        if ly <= canvas_rect.bottom() + 1.0 {
                            painter.line_segment(
                                [Pos2::new(canvas_rect.left(), ly), Pos2::new(canvas_rect.right(), ly)],
                                grid_line,
                            );
                        }
                    }
                    let (sx, sy) = grid.slot_to_norm(tc, tr);
                    let slot_rect = Rect::from_min_size(
                        Pos2::new(
                            canvas_rect.left() + sx * canvas_rect.width(),
                            canvas_rect.top() + sy * canvas_rect.height(),
                        ),
                        Vec2::new(
                            grid.cell_w * canvas_rect.width(),
                            grid.cell_h * canvas_rect.height(),
                        ),
                    );
                    painter.rect_filled(
                        slot_rect,
                        CornerRadius::same(5),
                        Color32::from_rgba_unmultiplied(59, 130, 246, 38),
                    );
                    painter.rect_stroke(
                        slot_rect,
                        CornerRadius::same(5),
                        Stroke::new(1.4_f32, pal.accent),
                        StrokeKind::Inside,
                    );
                }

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
                            Stroke::new(1.6_f32, pal.accent),
                            StrokeKind::Outside,
                        );
                        if self.drag_mode.is_some() {
                            let tag = format!("{:.0}%, {:.0}%", item.x * 100.0, item.y * 100.0);
                            let tag_rect = Rect::from_min_size(
                                Pos2::new(r.left(), (r.top() - 20.0).max(canvas_rect.top() + 2.0)),
                                Vec2::new(72.0, 17.0),
                            );
                            painter.rect_filled(tag_rect, CornerRadius::same(4), pal.accent);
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
                            painter.circle_stroke(center, 5.0, Stroke::new(1.8_f32, pal.accent));
                        }
                    } else if let Some(p) = pointer_pos {
                        if r.contains(p) && self.drag_mode.is_none() {
                            painter.rect_stroke(
                                r,
                                CornerRadius::same(4),
                                Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(147, 197, 253, 150),
                                ),
                                StrokeKind::Outside,
                            );
                        }
                    }
                }

                let primary_just_pressed = ctx.input(|i| i.pointer.primary_pressed());
                let hit_canvas_press =
                    primary_just_pressed && (resp.hovered() || resp.is_pointer_button_down_on());

                if hit_canvas_press || resp.drag_started() {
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
                            self.drag_start_snapshot = Some(self.config.active_scene().clone());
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
                                .map(|it| (it.id, it.x, it.y, it.locked, matches!(it.kind, ItemKind::FakeIcon { .. })));
                            if let Some((id, ix, iy, locked, is_icon)) = hit {
                                self.selected_item_id = Some(id);
                                if !locked {
                                    self.drag_start_snapshot =
                                        Some(self.config.active_scene().clone());
                                    self.drag_mode = Some(DragMode::Move {
                                        item_id: id,
                                        offset_x: norm_x - ix,
                                        offset_y: norm_y - iy,
                                    });
                                    self.drag_orig_slot = if is_icon {
                                        Some(grid.norm_to_slot(ix, iy))
                                    } else {
                                        None
                                    };
                                    self.drag_target_slot = self.drag_orig_slot;
                                } else {
                                    self.drag_mode = None;
                                    self.drag_orig_slot = None;
                                    self.drag_target_slot = None;
                                }
                            } else {
                                self.selected_item_id = None;
                                self.drag_mode = None;
                                self.drag_orig_slot = None;
                                self.drag_target_slot = None;
                            }
                        }
                    }
                }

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
                                let is_icon = self
                                    .config
                                    .active_scene()
                                    .items
                                    .iter()
                                    .find(|i| i.id == item_id)
                                    .map(|i| matches!(i.kind, ItemKind::FakeIcon { .. }))
                                    .unwrap_or(false);

                                if is_icon && snap {
                                    // 假桌面图标：严格吸附到 Windows 原生桌面网格 (col, row)
                                    let raw_x = norm_x - offset_x;
                                    let raw_y = norm_y - offset_y;
                                    let slot = grid.norm_to_slot(raw_x, raw_y);
                                    self.drag_target_slot = Some(slot);
                                    let (sx, sy) = grid.slot_to_norm(slot.0, slot.1);
                                    if let Some(it) = self
                                        .config
                                        .active_scene_mut()
                                        .items
                                        .iter_mut()
                                        .find(|i| i.id == item_id)
                                    {
                                        if (it.x - sx).abs() > 0.0001 || (it.y - sy).abs() > 0.0001
                                        {
                                            it.x = sx;
                                            it.y = sy;
                                            it.w = grid.cell_w;
                                            it.h = grid.cell_h;
                                            self.mark_changed(false);
                                        }
                                    }
                                } else if let Some(it) = self
                                    .config
                                    .active_scene_mut()
                                    .items
                                    .iter_mut()
                                    .find(|i| i.id == item_id)
                                {
                                    self.drag_target_slot = None;
                                    let mut nx =
                                        (norm_x - offset_x).clamp(0.0, (1.0 - it.w).max(0.0));
                                    let mut ny =
                                        (norm_y - offset_y).clamp(0.0, (1.0 - it.h).max(0.0));
                                    if snap {
                                        nx = (nx * 100.0).round() / 100.0;
                                        ny = (ny * 100.0).round() / 100.0;
                                    }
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

                if (resp.drag_stopped() || ctx.input(|i| i.pointer.primary_released()))
                    && self.drag_mode.is_some()
                {
                    // 若松手时假图标落在已被另一图标占据的网格，自动与原格交换或避让至最近空位
                    if let (Some(DragMode::Move { item_id, .. }), Some(target_slot)) =
                        (self.drag_mode, self.drag_target_slot)
                    {
                        let occupant_id = self
                            .config
                            .active_scene()
                            .items
                            .iter()
                            .find(|i| {
                                i.id != item_id
                                    && matches!(i.kind, ItemKind::FakeIcon { .. })
                                    && grid.norm_to_slot(i.x, i.y) == target_slot
                            })
                            .map(|i| i.id);
                        if let Some(occ_id) = occupant_id {
                            if let Some(orig) = self.drag_orig_slot {
                                if orig != target_slot {
                                    // 互换位置（与 Windows 原生桌面交互一致）
                                    let (ox, oy) = grid.slot_to_norm(orig.0, orig.1);
                                    if let Some(occ) = self
                                        .config
                                        .active_scene_mut()
                                        .items
                                        .iter_mut()
                                        .find(|i| i.id == occ_id && !i.locked)
                                    {
                                        occ.x = ox;
                                        occ.y = oy;
                                        self.preview_dirty = true;
                                    } else {
                                        let free = grid.nearest_free_slot(
                                            &self.config.active_scene().items,
                                            target_slot,
                                            Some(item_id),
                                        );
                                        let (fx, fy) = grid.slot_to_norm(free.0, free.1);
                                        if let Some(me) = self
                                            .config
                                            .active_scene_mut()
                                            .items
                                            .iter_mut()
                                            .find(|i| i.id == item_id)
                                        {
                                            me.x = fx;
                                            me.y = fy;
                                            self.preview_dirty = true;
                                        }
                                    }
                                }
                            }
                        }
                    }

                    self.drag_mode = None;
                    self.drag_orig_slot = None;
                    self.drag_target_slot = None;
                    self.snap_guide_x = None;
                    self.snap_guide_y = None;
                    if let Some(before) = self.drag_start_snapshot.take() {
                        if &before != self.config.active_scene() {
                            self.history.record(before);
                        }
                    }
                    self.push_to_engine_now();
                    self.save_config_now();
                }

                let dropped = ctx.input(|i| i.raw.dropped_files.clone());
                let shift_down = ctx.input(|i| i.modifiers.shift);
                if !dropped.is_empty() {
                    let drop_pos = pointer_pos.map(|p| {
                        (
                            ((p.x - canvas_rect.left()) / canvas_rect.width()).clamp(0.02, 0.96),
                            ((p.y - canvas_rect.top()) / canvas_rect.height()).clamp(0.02, 0.92),
                        )
                    });
                    for f in &dropped {
                        if let Some(path) = &f.path {
                            self.add_dropped_file(path, drop_pos, shift_down, grid);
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
                        Stroke::new(2.0_f32, pal.accent),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        canvas_rect.center(),
                        Align2::CENTER_CENTER,
                        "松手即可摆放到假桌面（按住 Shift 拖入图片可设为壁纸）",
                        FontId::proportional(14.5),
                        Color32::WHITE,
                    );
                }

                if !ctx.wants_keyboard_input() {
                    let (want_undo, want_redo) = ctx.input(|i| {
                        let cmd = i.modifiers.command || i.modifiers.ctrl;
                        let z = i.key_pressed(egui::Key::Z);
                        let y = i.key_pressed(egui::Key::Y);
                        let undo = cmd && !i.modifiers.shift && z;
                        let redo = cmd && (y || (i.modifiers.shift && z));
                        (undo, redo)
                    });
                    if want_undo {
                        self.perform_undo();
                    } else if want_redo {
                        self.perform_redo();
                    }
                }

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
                        let dup = (i.modifiers.command || i.modifiers.ctrl)
                            && i.key_pressed(egui::Key::D);
                        (del, dup, dx, dy)
                    });
                    if del {
                        self.delete_selected_item();
                    } else if dup {
                        self.duplicate_selected_item();
                    } else if dx != 0.0 || dy != 0.0 {
                        if let Some(id) = self.selected_item_id {
                            let before = self.config.active_scene().clone();
                            let mut moved = false;
                            if let Some(it) = self
                                .config
                                .active_scene_mut()
                                .items
                                .iter_mut()
                                .find(|i| i.id == id && !i.locked)
                            {
                                it.x = (it.x + dx).clamp(0.0, (1.0 - it.w).max(0.0));
                                it.y = (it.y + dy).clamp(0.0, (1.0 - it.h).max(0.0));
                                moved = true;
                            }
                            if moved {
                                self.record_inspector_before_snapshot(before);
                                self.mark_changed(true);
                            }
                        }
                    }
                }

                ui.add_space(6.0);
                let st = self.engine.status();
                let active_toast = self
                    .toast_msg
                    .as_ref()
                    .filter(|(_, t)| t.elapsed() < Duration::from_secs(4))
                    .map(|(msg, _)| msg.as_str());
                ui.horizontal(|ui| {
                    if self.pending_file_pick.is_some() {
                        ui.label(
                            RichText::new("请在弹出的文件选择窗口中选择文件（不阻塞主界面）…")
                                .size(12.0)
                                .color(pal.accent),
                        );
                    } else if let Some(msg) = active_toast {
                        ui.label(RichText::new(msg).size(12.0).color(pal.positive));
                    } else {
                        let hk_tag = if st.hotkeys_registered {
                            " · 热键就绪"
                        } else {
                            ""
                        };
                        ui.label(
                            RichText::new(format!(
                                "{} · 已护航 {} 块屏幕{hk_tag}",
                                st.desktop_desc, st.active_overlay_count
                            ))
                            .size(12.0)
                            .color(pal.text_muted),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let badge_label = if self.show_projection_viewport {
                            "投影输出中 · 诊断"
                        } else {
                            "兼容与诊断"
                        };
                        let resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(badge_label)
                                        .size(11.5)
                                        .color(if self.show_projection_viewport {
                                            pal.positive
                                        } else {
                                            pal.accent
                                        }),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_text("查看系统版本与能力矩阵、全局快捷键、独立投影输出与方案导入导出");
                        if resp.clicked() {
                            self.show_compat_modal = true;
                        }
                    });
                });
            });
    }

    fn draw_verify_modal(&mut self, ctx: &egui::Context, monitors: &[MonitorInfo]) {
        if !self.show_verify_modal {
            return;
        }
        let pal = self.palette();
        let mut open = self.show_verify_modal;
        egui::Window::new("录屏视角实拍验证")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(760.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::new()
                    .fill(pal.bg_panel)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(16))
                    .stroke(Stroke::new(1.0_f32, pal.border_strong)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(&self.verify_msg)
                        .size(12.5)
                        .color(pal.text_secondary),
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
                    if primary_button(ui, &pal, Some(Icon::Camera), "重新实拍", 30.0).clicked() {
                        self.trigger_verify_capture(ctx, monitors);
                    }
                    ui.label(
                        RichText::new("正常打开的浏览器/软件窗口会按预期显示在假桌面之上。")
                            .size(12.0)
                            .color(pal.text_muted),
                    );
                });
            });
        self.show_verify_modal = open;
    }

    // =========================================================================
    // 系统兼容与诊断弹窗（跨平台能力矩阵、快捷键、通用投影模式、方案导入导出）
    // =========================================================================
    fn draw_compat_modal(&mut self, ctx: &egui::Context, st: &EngineStatus) {
        if !self.show_compat_modal {
            return;
        }
        let pal = self.palette();
        let mut open = self.show_compat_modal;
        let mut req_export_scene = false;
        let mut req_import_scene = false;
        let mut req_export_png = false;
        let mut req_copy_diag = false;
        let mut cfg_changed = false;

        let max_body_h = (ctx.screen_rect().height() - 110.0).clamp(260.0, 520.0);

        egui::Window::new("系统兼容与诊断")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(564.0)
            .max_width(580.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::new()
                    .fill(pal.bg_panel)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, pal.border_strong)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(max_body_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;

                        // 卡片 1：运行环境与能力矩阵
                        inspector_card(ui, &pal, "运行环境与能力矩阵", |ui| {
                            egui::Grid::new("compat_env_grid")
                                .num_columns(2)
                                .spacing([12.0, 3.0])
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("操作系统").size(12.0).color(pal.text_muted),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} · {}",
                                            st.os_env.os_name, st.os_env.desktop_env
                                        ))
                                        .size(12.0)
                                        .strong()
                                        .color(pal.text_primary),
                                    );
                                    ui.end_row();

                                    ui.label(
                                        RichText::new("桌面拓扑").size(12.0).color(pal.text_muted),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} · {} 块屏 · 网格 {}×{}px",
                                            st.desktop_desc,
                                            st.monitors.len(),
                                            st.desktop_icon_grid_px.0,
                                            st.desktop_icon_grid_px.1
                                        ))
                                        .size(12.0)
                                        .color(pal.text_secondary),
                                    );
                                    ui.end_row();
                                });

                            ui.add_space(6.0);
                            let caps = &st.capabilities;
                            let cap_items = [
                                ("零切换双视角隐身", caps.native_dual_view_stealth),
                                ("控制台反录屏保护", caps.capture_excluded_console),
                                ("原生托盘与重启自愈", caps.native_system_tray),
                                ("系统级全局快捷键", caps.global_hotkeys),
                                ("独立假桌面投影窗口", caps.standalone_projection_window),
                                ("OBS 实时 PNG 联动", caps.live_png_export_bridge),
                            ];
                            egui::Grid::new("compat_caps_grid")
                                .num_columns(2)
                                .spacing([16.0, 4.0])
                                .show(ui, |ui| {
                                    for (idx, (label, ok)) in cap_items.iter().enumerate() {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            let (dot_r, _) = ui.allocate_exact_size(
                                                Vec2::splat(7.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                dot_r.center(),
                                                3.2,
                                                if *ok { pal.positive } else { pal.text_muted },
                                            );
                                            ui.label(
                                                RichText::new(*label).size(12.0).color(if *ok {
                                                    pal.text_primary
                                                } else {
                                                    pal.text_muted
                                                }),
                                            );
                                            ui.label(
                                                RichText::new(if *ok { "支持" } else { "已降级" })
                                                    .size(11.0)
                                                    .color(if *ok {
                                                        pal.positive
                                                    } else {
                                                        pal.text_muted
                                                    }),
                                            );
                                        });
                                        if idx % 2 == 1 {
                                            ui.end_row();
                                        }
                                    }
                                });

                            if !caps.notes.is_empty() {
                                ui.add_space(4.0);
                                for note in &caps.notes {
                                    ui.label(
                                        RichText::new(format!("• {note}"))
                                            .size(11.0)
                                            .color(pal.text_muted),
                                    );
                                }
                            }
                        });

                        // 卡片 2：跨平台兼容输出与全局热键
                        inspector_card(ui, &pal, "跨平台兼容输出与全局热键", |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        let (ir, _) = ui
                                            .allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                        paint_icon(
                                            ui.painter(),
                                            ir,
                                            Icon::Monitor,
                                            if self.show_projection_viewport {
                                                pal.positive
                                            } else {
                                                pal.text_secondary
                                            },
                                        );
                                        ui.label(
                                            RichText::new(
                                                "独立假桌面投影窗口（全平台 OBS 窗口采集）",
                                            )
                                            .size(12.0)
                                            .color(pal.text_primary),
                                        );
                                    });
                                    ui.label(
                                        RichText::new(
                                            "适配 macOS / Linux Wayland / 老版 Win10，可在 OBS 中选择窗口采集",
                                        )
                                        .size(11.0)
                                        .color(pal.text_muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        toggle_switch(
                                            ui,
                                            &pal,
                                            &mut self.show_projection_viewport,
                                            pal.positive,
                                        );
                                    },
                                );
                            });

                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let hk_state = if !st.capabilities.global_hotkeys {
                                    "当前平台不支持系统级全局热键"
                                } else if !self.config.global_hotkeys_enabled {
                                    "已关闭"
                                } else if st.hotkeys_registered {
                                    "已注册：Ctrl+Alt+Shift+D 开关隐身 · Ctrl+Alt+Shift+N 切方案"
                                } else {
                                    "等待注册或热键被其他软件占用"
                                };
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("系统级全局快捷键")
                                            .size(12.0)
                                            .color(pal.text_primary),
                                    );
                                    ui.label(
                                        RichText::new(hk_state).size(11.0).color(pal.text_muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if toggle_switch(
                                            ui,
                                            &pal,
                                            &mut self.config.global_hotkeys_enabled,
                                            pal.accent,
                                        )
                                        .changed()
                                        {
                                            cfg_changed = true;
                                        }
                                    },
                                );
                            });

                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let png_path_disp = st.live_png_path.clone().unwrap_or_else(|| {
                                    AppConfig::config_dir()
                                        .join("live_fake_desktop.png")
                                        .to_string_lossy()
                                        .to_string()
                                });
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(
                                            "实时同步导出 live_fake_desktop.png（OBS 图像源联动）",
                                        )
                                        .size(12.0)
                                        .color(pal.text_primary),
                                    );
                                    ui.label(
                                        RichText::new(png_path_disp)
                                            .size(10.5)
                                            .monospace()
                                            .color(pal.text_muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if toggle_switch(
                                            ui,
                                            &pal,
                                            &mut self.config.sync_live_png,
                                            pal.accent,
                                        )
                                        .changed()
                                        {
                                            cfg_changed = true;
                                        }
                                    },
                                );
                            });
                        });

                        // 卡片 3：方案分享、高清导出与配置目录（5 按钮单行整齐排布）
                        inspector_card(ui, &pal, "方案分享、导出与工具", |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if secondary_button(ui, &pal, "导出方案", Some(96.0), 28.0)
                                    .on_hover_text(
                                        "将当前假桌面导出为 .dcscene.json 便于备份或跨设备分享",
                                    )
                                    .clicked()
                                {
                                    req_export_scene = true;
                                }
                                if secondary_button(ui, &pal, "导入方案", Some(96.0), 28.0)
                                    .on_hover_text(
                                        "从 .dcscene.json 文件导入假桌面方案（自动避免 ID 冲突）",
                                    )
                                    .clicked()
                                {
                                    req_import_scene = true;
                                }
                                if secondary_button(ui, &pal, "导出 PNG", Some(96.0), 28.0)
                                    .on_hover_text("按当前显示器原生分辨率导出当前假桌面高清 PNG")
                                    .clicked()
                                {
                                    req_export_png = true;
                                }
                                if secondary_button(ui, &pal, "配置目录", Some(96.0), 28.0)
                                    .on_hover_text(
                                        "在系统文件管理器中打开持久化配置与实时 PNG 目录",
                                    )
                                    .clicked()
                                {
                                    open_directory_in_file_manager(&AppConfig::config_dir());
                                }
                                if secondary_button(ui, &pal, "复制诊断", Some(96.0), 28.0)
                                    .on_hover_text(
                                        "复制系统版本、拓扑与能力矩阵摘要，方便反馈兼容问题",
                                    )
                                    .clicked()
                                {
                                    req_copy_diag = true;
                                }
                            });
                        });
                    });
            });

        self.show_compat_modal = open;

        if cfg_changed {
            self.push_to_engine_now();
            self.save_config_now();
        }
        if req_export_scene {
            let scene = self.config.active_scene().clone();
            let default_name = format!("{}.dcscene.json", sanitize_filename(&scene.name));
            self.spawn_file_picker(ctx, FilePickTarget::ExportScenePreset { scene }, move || {
                rfd::FileDialog::new()
                    .set_title("导出 DeskCloak 假桌面方案")
                    .set_file_name(&default_name)
                    .add_filter("DeskCloak 方案", &["json"])
                    .save_file()
            });
        }
        if req_import_scene {
            self.spawn_file_picker(ctx, FilePickTarget::ImportScenePreset, || {
                rfd::FileDialog::new()
                    .set_title("导入 DeskCloak 假桌面方案")
                    .add_filter("DeskCloak 方案", &["json"])
                    .pick_file()
            });
        }
        if req_export_png {
            let scene = self.config.active_scene().clone();
            let (w, h) = st
                .monitors
                .get(self.selected_monitor_idx)
                .or_else(|| st.monitors.first())
                .map(|m| (m.width.clamp(640, 3840) as u32, m.height.clamp(360, 2160) as u32))
                .unwrap_or((1920, 1080));
            let default_name = format!("{}_{w}x{h}.png", sanitize_filename(&scene.name));
            self.spawn_file_picker(
                ctx,
                FilePickTarget::ExportDesktopPng {
                    scene,
                    width: w,
                    height: h,
                },
                move || {
                    rfd::FileDialog::new()
                        .set_title("导出高清假桌面 PNG")
                        .set_file_name(&default_name)
                        .add_filter("PNG 图片", &["png"])
                        .save_file()
                },
            );
        }
        if req_copy_diag {
            let summary = format!(
                "DeskCloak v{}\nOS: {} ({})\nDesktop: {}\nTopology: {}\nMonitors: {}\nGrid: {}x{}px\nDualViewStealth: {}\nConsoleExclude: {}\nHotkeysRegistered: {}\nLivePngSync: {}\nConfigDir: {}",
                env!("CARGO_PKG_VERSION"),
                st.os_env.os_name,
                st.os_env.os_version,
                st.os_env.desktop_env,
                st.desktop_desc,
                st.monitors.len(),
                st.desktop_icon_grid_px.0,
                st.desktop_icon_grid_px.1,
                st.capabilities.native_dual_view_stealth,
                st.capabilities.capture_excluded_console,
                st.hotkeys_registered,
                self.config.sync_live_png,
                AppConfig::config_dir().display()
            );
            ctx.copy_text(summary);
            self.set_toast("已复制系统兼容诊断报告到剪贴板");
        }
    }

    // =========================================================================
    // 独立假桌面投影窗口（全平台通用 OBS 窗口采集输出，适配 macOS/Linux/老 Win10）
    // =========================================================================
    fn draw_projection_viewport(&mut self, ctx: &egui::Context) {
        if !self.show_projection_viewport || self.ui_shot_path.is_some() {
            return;
        }
        let tex_info = self.preview_tex.as_ref().map(|t| (t.id(), t.size_vec2()));
        let mut close_req = false;

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("deskcloak_standalone_projection"),
            egui::ViewportBuilder::default()
                .with_title("DeskCloak · 假桌面独立输出（OBS 窗口采集）")
                .with_inner_size([1280.0, 720.0])
                .with_min_inner_size([480.0, 270.0]),
            |vctx, class| {
                if vctx.input(|i| i.viewport().close_requested()) {
                    close_req = true;
                }
                let paint_body = |ui: &mut Ui| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, Color32::BLACK);
                    if let Some((tid, sz)) = tex_info {
                        let aspect = sz.x / sz.y.max(1.0);
                        let avail = rect.size();
                        let (dw, dh) = if avail.x / avail.y.max(1.0) > aspect {
                            (avail.y * aspect, avail.y)
                        } else {
                            (avail.x, avail.x / aspect)
                        };
                        let dst = Rect::from_center_size(rect.center(), Vec2::new(dw, dh));
                        ui.painter().image(
                            tid,
                            dst,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                };

                if class == egui::ViewportClass::Embedded {
                    egui::Window::new("DeskCloak · 假桌面独立输出")
                        .default_size([640.0, 360.0])
                        .show(vctx, paint_body);
                } else {
                    egui::CentralPanel::default()
                        .frame(Frame::new().fill(Color32::BLACK).inner_margin(Margin::ZERO))
                        .show(vctx, paint_body);
                }
            },
        );

        if close_req {
            self.show_projection_viewport = false;
        }
    }
}

impl eframe::App for DeskCloakApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sync_window_theme_and_hwnd(ctx);
        self.handle_tray_events(ctx);

        if self.engine.is_force_quit_requested() {
            self.really_quit = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.really_quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.editor_was_visible = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.save_config_now();
        }

        if self.engine_sync_pending && self.last_engine_push.elapsed() >= Duration::from_millis(50)
        {
            self.push_to_engine_now();
        }

        if self.config_save_pending && self.last_save_time.elapsed() >= Duration::from_millis(250) {
            self.save_config_now();
        }

        let st = self.engine.status();
        let monitors = st.monitors.clone();
        let icon_grid = self.current_icon_grid(&monitors, st.desktop_icon_grid_px);
        self.poll_file_picker(icon_grid);

        self.draw_top_bar(ctx, &monitors);
        self.draw_left_panel(ctx, icon_grid);
        self.draw_right_inspector(ctx);
        self.draw_center_canvas(ctx, &monitors, icon_grid);
        self.draw_verify_modal(ctx, &monitors);
        self.draw_compat_modal(ctx, &st);
        self.draw_projection_viewport(ctx);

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

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "deskcloak_scene".into()
    } else {
        trimmed.to_string()
    }
}

fn draw_canvas_dot_grid(painter: &egui::Painter, rect: Rect, dot_col: Color32) {
    let step = 22.0;
    let mut y = rect.top() + 10.0;
    while y < rect.bottom() {
        let mut x = rect.left() + 10.0;
        while x < rect.right() {
            painter.circle_filled(Pos2::new(x, y), 1.05, dot_col);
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
    let tb_line = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 32));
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
            Pos2::new(
                canvas_rect.right() - 10.0,
                ly + (canvas_rect.bottom() - ly) * 0.5,
            ),
            Align2::RIGHT_CENTER,
            "任务栏安全区",
            FontId::proportional(10.5),
            Color32::from_rgba_unmultiplied(237, 237, 240, 145),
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

fn top_divider(ui: &mut Ui, pal: &ThemePalette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 20.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(rect.center().x, rect.top()), Pos2::new(rect.center().x, rect.bottom())],
        Stroke::new(1.0_f32, pal.border_subtle),
    );
}

fn hairline_h(ui: &mut Ui, pal: &ThemePalette) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.center().y), Pos2::new(rect.right(), rect.center().y)],
        Stroke::new(1.0_f32, pal.border_subtle),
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
        // 必须解预乘还原真实 RGB，避免半透明底色每次编辑越拖越黑
        *rgba = c.to_srgba_unmultiplied();
    }
    changed
}

fn install_cjk_font(ctx: &egui::Context, shared_font: Option<Arc<Vec<u8>>>) {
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
}

fn apply_egui_theme(ctx: &egui::Context, theme: UiTheme) {
    let pal = ThemePalette::for_theme(theme);
    let egui_theme = if pal.is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(egui_theme);

    let mut visuals = if pal.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.dark_mode = pal.is_dark;
    visuals.override_text_color = Some(pal.text_primary);
    visuals.panel_fill = pal.bg_panel;
    visuals.window_fill = pal.bg_card;
    visuals.extreme_bg_color = pal.bg_input;
    visuals.faint_bg_color = pal.bg_raised;
    visuals.code_bg_color = pal.bg_input;
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border_strong);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);

    visuals.widgets.noninteractive.bg_fill = pal.bg_card;
    visuals.widgets.noninteractive.weak_bg_fill = pal.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_secondary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = pal.bg_raised;
    visuals.widgets.inactive.weak_bg_fill = pal.bg_raised;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border_strong);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = pal.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = pal.bg_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = pal.bg_active;
    visuals.widgets.active.weak_bg_fill = pal.bg_active;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    visuals.widgets.open.bg_fill = pal.bg_raised;
    visuals.widgets.open.weak_bg_fill = pal.bg_raised;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, pal.border_strong);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(7);

    // 同步双槽，防止系统主题广播意外打断用户手动选择的主题
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals(visuals);

    ctx.style_mut(|s| {
        s.spacing.text_edit_width = 236.0;
        s.spacing.button_padding = Vec2::new(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
    });
}

#[cfg(test)]
mod ui_interaction_tests {
    use super::*;
    use crate::model::{BackgroundConfig, BackgroundKind, UiTheme, WallpaperFit};
    use egui::{Event, Modifiers, PointerButton, RawInput};

    fn make_headless_app(cfg_path: std::path::PathBuf) -> (egui::Context, DeskCloakApp) {
        let ctx = egui::Context::default();
        let config = AppConfig {
            enabled: false, // 单元测试不修改真实屏幕叠加层
            ..Default::default()
        };
        apply_egui_theme(&ctx, config.ui_theme);
        let engine = OverlayEngineHandle::start(config.clone(), None);
        let app = DeskCloakApp {
            config,
            engine,
            preview_renderer: DesktopRenderer::new(None),
            preview_tex: None,
            preview_dirty: true,
            last_preview_clock_tick: Instant::now(),
            last_engine_push: Instant::now() - Duration::from_secs(1),
            engine_sync_pending: false,
            config_save_pending: false,
            last_save_time: Instant::now(),
            editor_hwnd: 0,
            applied_theme: Some(UiTheme::Light),
            applied_titlebar_theme: Some(UiTheme::Light),
            applied_editor_affinity: Some(true),
            editor_was_visible: true,
            affinity_refresh_frames: 0,
            selected_item_id: None,
            selected_monitor_idx: 0,
            drag_mode: None,
            drag_orig_slot: None,
            drag_target_slot: None,
            snap_guide_x: None,
            snap_guide_y: None,
            really_quit: false,
            show_verify_modal: false,
            verify_tex: None,
            verify_msg: String::new(),
            show_compat_modal: false,
            show_projection_viewport: false,
            history: SceneHistory::new(50),
            drag_start_snapshot: None,
            last_inspector_edit_at: None,
            renaming_scene: false,
            focus_rename_box: false,
            scroll_to_active_scene: false,
            toast_msg: None,
            pending_file_pick: None,
            ui_shot_path: None,
            ui_shot_frames: 0,
            test_config_path: Some(cfg_path),
        };
        (ctx, app)
    }

    fn run_frame(ctx: &egui::Context, app: &mut DeskCloakApp, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 780.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |c| {
            let monitors = vec![MonitorInfo {
                device_name: r"\\.\DISPLAY1".into(),
                display_label: "主显示器 1 (1920×1080)".into(),
                primary: true,
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
                work_left: 0,
                work_top: 0,
                work_width: 1920,
                work_height: 1032,
            }];
            let grid = app.current_icon_grid(&monitors, (76, 100));
            app.draw_top_bar(c, &monitors);
            app.draw_left_panel(c, grid);
            app.draw_right_inspector(c);
            app.draw_center_canvas(c, &monitors, grid);
        });
    }

    fn click_at(ctx: &egui::Context, app: &mut DeskCloakApp, x: f32, y: f32) {
        let pos = Pos2::new(x, y);
        // 1. 先悬停触发 hover 状态（专门复现旧版“悬停方案行就无法切换”的 Bug！）
        run_frame(ctx, app, vec![Event::PointerMoved(pos)]);
        // 2. 按下左键
        run_frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        // 3. 松开左键
        run_frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        // 4. 补一帧稳定状态
        run_frame(ctx, app, vec![Event::PointerMoved(pos)]);
    }

    #[test]
    fn test_ui_click_switch_scenes_and_keep_background_settings() {
        let cfg_path = std::env::temp_dir().join("deskcloak_headless_ui_test.json");
        let _ = std::fs::remove_file(&cfg_path);
        let (ctx, mut app) = make_headless_app(cfg_path.clone());

        // 预热两帧完成初始布局
        run_frame(&ctx, &mut app, vec![]);
        run_frame(&ctx, &mut app, vec![]);
        assert_eq!(app.config.active_scene_id, "clean_desk");

        // 1. 在左侧方案区点击第 2 个方案（「录屏分区工作台」），验证悬停后点击能正常切换并落盘
        // 顶栏56 + 面板padding14 + 标题行24 + item_spacing8 + 第1行33 + gap3 + 第2行中点16 ≈ y=154
        let mut switched_2nd = false;
        for y in [145.0, 152.0, 158.0] {
            click_at(&ctx, &mut app, 96.0, y);
            if app.config.active_scene_id == "studio_zones" {
                switched_2nd = true;
                break;
            }
        }
        assert!(
            switched_2nd,
            "Clicking 2nd scene row should switch active_scene_id to studio_zones, got {}",
            app.config.active_scene_id
        );
        let saved = AppConfig::load_from_path(&cfg_path).expect("config should be saved immediately");
        assert_eq!(saved.active_scene_id, "studio_zones");

        // 2. 点击第 3 个方案（「纯粹无图标壁纸」）
        let mut switched_3rd = false;
        for y in [180.0, 188.0, 194.0] {
            click_at(&ctx, &mut app, 96.0, y);
            if app.config.active_scene_id == "pure_minimal" {
                switched_3rd = true;
                break;
            }
        }
        assert!(
            switched_3rd,
            "Clicking 3rd scene row should switch active_scene_id to pure_minimal, got {}",
            app.config.active_scene_id
        );

        // 3. 测试右侧壁纸与背景模式切换与记忆保持
        // 先设置本地图片壁纸参数
        {
            let sc = app.config.active_scene_mut();
            sc.switch_background_kind(BackgroundKind::Image);
            sc.background = BackgroundConfig::Image {
                path: r"D:\demo\my_wallpaper.png".into(),
                fit: WallpaperFit::Contain,
                darken: 0.25,
                blur: 3.0,
            };
            sc.sync_background_memory();
        }
        app.mark_changed(true);
        run_frame(&ctx, &mut app, vec![]);

        // 右侧栏从 x = 1280 - 296 = 984 开始，内边距 14 => 内容起点 998
        // 点击「纯色」分段按钮（最右侧分段）
        let mut hit_solid = false;
        for y in [136.0, 146.0, 156.0] {
            for x in [1205.0, 1220.0] {
                click_at(&ctx, &mut app, x, y);
                if app.config.active_scene().background.kind() == BackgroundKind::Solid {
                    hit_solid = true;
                    break;
                }
            }
            if hit_solid {
                break;
            }
        }
        assert!(hit_solid, "Clicking Solid tab should switch background to Solid");

        // 在纯色模式下修改颜色并保存
        if let BackgroundConfig::Solid { color } = &mut app.config.active_scene_mut().background {
            *color = [16, 34, 38];
        }
        app.mark_changed(true);
        run_frame(&ctx, &mut app, vec![]);

        // 点击「本地图片」分段按钮（中间分段），验证之前的图片路径、填充、压暗、虚化 100% 保留！
        let mut hit_img = false;
        for y in [136.0, 146.0, 156.0] {
            for x in [1120.0, 1135.0] {
                click_at(&ctx, &mut app, x, y);
                if app.config.active_scene().background.kind() == BackgroundKind::Image {
                    hit_img = true;
                    break;
                }
            }
            if hit_img {
                break;
            }
        }
        assert!(hit_img, "Clicking Image tab should switch back to Image");
        assert_eq!(
            app.config.active_scene().background,
            BackgroundConfig::Image {
                path: r"D:\demo\my_wallpaper.png".into(),
                fit: WallpaperFit::Contain,
                darken: 0.25,
                blur: 3.0,
            }
        );

        // 重载磁盘配置，确认壁纸和记忆全部真实持久化！
        let reloaded = AppConfig::load_from_path(&cfg_path).expect("reloaded config");
        assert_eq!(reloaded.active_scene_id, "pure_minimal");
        assert_eq!(
            reloaded.active_scene().background,
            BackgroundConfig::Image {
                path: r"D:\demo\my_wallpaper.png".into(),
                fit: WallpaperFit::Contain,
                darken: 0.25,
                blur: 3.0,
            }
        );
        assert_eq!(reloaded.active_scene().bg_memory.solid_color, [16, 34, 38]);

        app.engine.shutdown();
        let _ = std::fs::remove_file(&cfg_path);
    }

    #[test]
    fn test_ui_undo_redo_and_compat_modal() {
        let cfg_path = std::env::temp_dir().join("deskcloak_headless_undo_test.json");
        let _ = std::fs::remove_file(&cfg_path);
        let (ctx, mut app) = make_headless_app(cfg_path.clone());
        let init_count = app.config.active_scene().items.len();

        // 添加一个摆件并验证撤销/重做
        app.add_item(DesktopItem {
            id: 0,
            x: 0.4,
            y: 0.4,
            w: 0.1,
            h: 0.1,
            opacity: 1.0,
            visible: true,
            locked: false,
            kind: ItemKind::FakeIcon {
                label: "撤销测试图标".into(),
                icon: IconSource::Builtin {
                    icon: BuiltinIcon::Folder,
                },
                text_color: [255, 255, 255],
            },
        });
        assert_eq!(app.config.active_scene().items.len(), init_count + 1);
        assert!(app.history.can_undo());

        app.perform_undo();
        assert_eq!(app.config.active_scene().items.len(), init_count);
        assert!(app.history.can_redo());

        app.perform_redo();
        assert_eq!(app.config.active_scene().items.len(), init_count + 1);

        // 打开系统兼容与诊断弹窗并跑帧验证零崩溃渲染
        app.show_compat_modal = true;
        let st = app.engine.status();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 780.0))),
            ..Default::default()
        };
        let _ = ctx.run(input, |c| {
            app.draw_compat_modal(c, &st);
        });
        assert!(app.show_compat_modal);

        app.engine.shutdown();
        let _ = std::fs::remove_file(&cfg_path);
    }
}
