#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icons;
mod model;
mod platform;
mod renderer;
mod ui;
mod widgets;

use crate::icons::app_window_icon_rgba;
use crate::model::AppConfig;
use crate::platform::{
    acquire_single_instance_or_activate, capture_monitor_as_recorder, enumerate_monitors,
    init_process_dpi_awareness, OverlayEngineHandle,
};
use crate::renderer::load_system_cjk_font_bytes;
use crate::ui::DeskCloakApp;
use std::time::Duration;

fn main() {
    init_process_dpi_awareness();

    // 自动化实机自检模式（验证双视角引擎与离线渲染）
    if std::env::args().any(|a| a == "--self-test") {
        run_self_test();
        return;
    }

    // 自动化 UI 实拍验收模式（启动真实窗口渲染几帧后 PrintWindow 截图并自动退出）
    let ui_shot_path = std::env::args()
        .skip_while(|a| a != "--ui-shot")
        .nth(1);

    let _mutex_guard = if ui_shot_path.is_none() {
        match acquire_single_instance_or_activate() {
            Some(h) => Some(h),
            None => return,
        }
    } else {
        None
    };

    let config = if ui_shot_path.is_some() {
        // UI 截图模式隔离默认配置，不读取也不改写用户系统临时目录中的真实配置
        let mut cfg = AppConfig {
            enabled: false,
            ..Default::default()
        };
        if let Some(t) = std::env::args().skip_while(|a| a != "--theme").nth(1) {
            cfg.ui_theme = if t.eq_ignore_ascii_case("dark") {
                crate::model::UiTheme::Dark
            } else {
                crate::model::UiTheme::Light
            };
        }
        cfg
    } else {
        let _ = std::fs::create_dir_all(AppConfig::config_dir());
        AppConfig::load_or_default()
    };
    let shared_font = load_system_cjk_font_bytes();
    let engine = OverlayEngineHandle::start(config.clone(), shared_font.clone());

    let (icon_rgba, icon_w, icon_h) = app_window_icon_rgba();
    let viewport = egui::ViewportBuilder::default()
        .with_title("DeskCloak · 录屏隐身假桌面")
        .with_inner_size([1280.0, 780.0])
        .with_min_inner_size([1020.0, 640.0])
        .with_drag_and_drop(true)
        .with_icon(egui::IconData {
            rgba: icon_rgba,
            width: icon_w,
            height: icon_h,
        });

    let native_options = eframe::NativeOptions {
        viewport,
        persist_window: ui_shot_path.is_none(),
        persistence_path: if ui_shot_path.is_none() {
            Some(AppConfig::config_dir())
        } else {
            None
        },
        ..Default::default()
    };

    let _ = eframe::run_native(
        "DeskCloak",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(DeskCloakApp::new(
                cc,
                config,
                engine,
                shared_font,
                ui_shot_path,
            )))
        }),
    );
}

fn run_self_test() {
    use crate::renderer::DesktopRenderer;
    use std::time::Instant;

    let out_path = std::env::args()
        .skip_while(|a| a != "--out")
        .nth(1)
        .unwrap_or_else(|| "deskcloak_selftest.txt".into());

    let cfg = AppConfig {
        enabled: true,
        ..Default::default()
    };
    let shared_font = load_system_cjk_font_bytes();

    // 1. 测试高清假桌面离线渲染质量与性能
    let mut renderer = DesktopRenderer::new(shared_font.clone());
    let t0 = Instant::now();
    let pm = renderer.render_scene(cfg.active_scene(), 1920, 1080);
    let render_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rgba_fake = DesktopRenderer::pixmap_to_rgba(&pm);

    let mut report = String::new();
    report.push_str(&format!("font_loaded={}\n", shared_font.is_some()));
    report.push_str(&format!("render_1080p_ms={render_ms:.2}\n"));

    if let Some(render_out) = std::env::args().skip_while(|a| a != "--render").nth(1) {
        if let Some(img) = image::RgbaImage::from_raw(1920, 1080, rgba_fake) {
            let _ = img.save(&render_out);
            report.push_str(&format!("render_saved={render_out}\n"));
        }
    }

    // 2. 启动真实双视角 Win32/DWM 隐身引擎并验证录屏视角捕获
    let mut engine = OverlayEngineHandle::start(cfg, shared_font);
    std::thread::sleep(Duration::from_millis(700));

    let st = engine.status();
    let mons = enumerate_monitors();
    report.push_str(&format!("os_name={}\n", st.os_env.os_name));
    report.push_str(&format!(
        "native_dual_view_stealth={}\n",
        st.capabilities.native_dual_view_stealth
    ));
    report.push_str(&format!("desktop_detected={}\n", st.desktop_detected));
    report.push_str(&format!("desktop_desc={}\n", st.desktop_desc));
    report.push_str(&format!("monitors_count={}\n", mons.len()));
    report.push_str(&format!("active_overlay_count={}\n", st.active_overlay_count));

    if let Some(m) = mons.first() {
        if let Some((w, h, rgba)) = capture_monitor_as_recorder(m) {
            report.push_str(&format!("capture_ok=true size={}x{} bytes={}\n", w, h, rgba.len()));
            if let Some(img_path) = std::env::args().skip_while(|a| a != "--shot").nth(1) {
                if let Some(buf) = image::RgbaImage::from_raw(w, h, rgba) {
                    let _ = buf.save(&img_path);
                    report.push_str(&format!("shot_saved={img_path}\n"));
                }
            }
        } else {
            report.push_str("capture_ok=false\n");
        }
    }

    engine.shutdown();
    report.push_str("shutdown_ok=true\n");
    let _ = std::fs::write(&out_path, &report);
}
