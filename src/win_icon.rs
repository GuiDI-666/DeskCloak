use crate::model::BuiltinIcon;
use std::path::Path;
use std::ptr::null_mut;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, SHFILEINFOW, SHGFI_DISPLAYNAME, SHGFI_ICON, SHGFI_LARGEICON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetIconInfo, HICON, ICONINFO,
};

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 从任意本地文件（.exe / .lnk / .ico / 文件夹 / 图片）提取显示名与高清 RGBA 像素（非预乘）
pub fn extract_file_icon_rgba(path: &str) -> Option<(u32, u32, Vec<u8>, String)> {
    // 若本身就是常见图片文件，优先直接按高清图片解码（比 Shell 32x32 图标更清晰）
    let p = Path::new(path);
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let fallback_name = p
        .file_stem()
        .or_else(|| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("文件")
        .to_string();

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "ico") {
        if let Ok(img) = crate::renderer::decode_image_by_magic(path) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            return Some((w, h, rgba.into_raw(), fallback_name));
        }
    }

    unsafe {
        let wide = to_wide_null(path);
        let mut shfi: SHFILEINFOW = std::mem::zeroed();
        let res = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut shfi,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_DISPLAYNAME,
        );
        if res == 0 || shfi.hIcon.is_null() {
            return None;
        }

        let display_name = {
            let end = shfi
                .szDisplayName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(shfi.szDisplayName.len());
            let s = String::from_utf16_lossy(&shfi.szDisplayName[..end]);
            if s.trim().is_empty() {
                fallback_name
            } else {
                s
            }
        };

        let result = hicon_to_rgba(shfi.hIcon).map(|(w, h, data)| (w, h, data, display_name));
        DestroyIcon(shfi.hIcon);
        result
    }
}

unsafe fn hicon_to_rgba(hicon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    let mut info: ICONINFO = std::mem::zeroed();
    if GetIconInfo(hicon, &mut info) == 0 {
        return None;
    }

    let hbm_color = info.hbmColor;
    let hbm_mask = info.hbmMask;

    let res = if !hbm_color.is_null() {
        let mut bm: BITMAP = std::mem::zeroed();
        if GetObjectW(
            hbm_color,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut _,
        ) == 0
        {
            None
        } else {
            let w = bm.bmWidth.max(1) as u32;
            let h = bm.bmHeight.abs().max(1) as u32;
            let hdc = CreateCompatibleDC(null_mut());
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            let rows = GetDIBits(
                hdc,
                hbm_color,
                0,
                h,
                bgra.as_mut_ptr() as *mut _,
                &mut bmi,
                DIB_RGB_COLORS,
            );
            DeleteDC(hdc);
            if rows == 0 {
                None
            } else {
                // 检查是否全 0 alpha（旧式非 32bpp 图标需要用 mask 补 alpha）
                let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
                let mut mask_bits = Vec::new();
                if !has_alpha && !hbm_mask.is_null() {
                    let hdc2 = CreateCompatibleDC(null_mut());
                    mask_bits.resize((w * h * 4) as usize, 0);
                    GetDIBits(
                        hdc2,
                        hbm_mask,
                        0,
                        h,
                        mask_bits.as_mut_ptr() as *mut _,
                        &mut bmi,
                        DIB_RGB_COLORS,
                    );
                    DeleteDC(hdc2);
                }

                let mut rgba = vec![0u8; (w * h * 4) as usize];
                for i in 0..(w * h) as usize {
                    let b = bgra[i * 4];
                    let g = bgra[i * 4 + 1];
                    let r = bgra[i * 4 + 2];
                    let a = if has_alpha {
                        bgra[i * 4 + 3]
                    } else if !mask_bits.is_empty() {
                        if mask_bits[i * 4] == 0 {
                            255
                        } else {
                            0
                        }
                    } else {
                        255
                    };
                    rgba[i * 4] = r;
                    rgba[i * 4 + 1] = g;
                    rgba[i * 4 + 2] = b;
                    rgba[i * 4 + 3] = a;
                }
                Some((w, h, rgba))
            }
        }
    } else {
        None
    };

    if !hbm_color.is_null() {
        DeleteObject(hbm_color);
    }
    if !hbm_mask.is_null() {
        DeleteObject(hbm_mask);
    }
    res
}

/// 绘制高精度矢量内置假桌面图标（输出预乘 RGBA Pixmap，size x size）
pub fn render_builtin_icon(icon: BuiltinIcon, size: u32) -> Pixmap {
    let sz = size.clamp(24, 256);
    let mut pm = Pixmap::new(sz, sz).unwrap();
    let s = sz as f32 / 64.0;
    let tf = Transform::from_scale(s, s);

    let fill_rr = |pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color| {
        if let Some(path) = rounded_rect_path(x, y, w, h, r) {
            let mut paint = Paint::default();
            paint.set_color(c);
            paint.anti_alias = true;
            pm.fill_path(&path, &paint, FillRule::Winding, tf, None);
        }
    };

    let stroke_rr = |pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color, lw: f32| {
        if let Some(path) = rounded_rect_path(x, y, w, h, r) {
            let mut paint = Paint::default();
            paint.set_color(c);
            paint.anti_alias = true;
            let mut stroke = Stroke::default();
            stroke.width = lw;
            pm.stroke_path(&path, &paint, &stroke, tf, None);
        }
    };

    match icon {
        BuiltinIcon::ThisPc => {
            // 底座与支架
            fill_rr(&mut pm, 26.0, 46.0, 12.0, 7.0, 1.5, Color::from_rgba8(148, 163, 184, 255));
            fill_rr(&mut pm, 18.0, 52.0, 28.0, 4.5, 2.2, Color::from_rgba8(203, 213, 225, 255));
            // 外框阴影
            fill_rr(&mut pm, 7.0, 10.0, 50.0, 38.0, 5.0, Color::from_rgba8(15, 23, 42, 130));
            // 显示器边框
            fill_rr(&mut pm, 6.0, 8.0, 52.0, 38.0, 5.0, Color::from_rgba8(226, 232, 240, 255));
            // 蓝色屏幕画面
            fill_rr(&mut pm, 9.5, 11.5, 45.0, 31.0, 2.5, Color::from_rgba8(37, 99, 235, 255));
            // 屏幕光带装饰
            fill_rr(&mut pm, 13.0, 15.0, 26.0, 14.0, 3.0, Color::from_rgba8(96, 165, 250, 160));
            fill_rr(&mut pm, 28.0, 24.0, 22.0, 14.0, 3.0, Color::from_rgba8(56, 189, 248, 140));
            stroke_rr(&mut pm, 6.0, 8.0, 52.0, 38.0, 5.0, Color::from_rgba8(148, 163, 184, 200), 1.2);
        }
        BuiltinIcon::RecycleBin => {
            // 桶身
            let mut pb = PathBuilder::new();
            pb.move_to(14.0, 16.0);
            pb.line_to(50.0, 16.0);
            pb.line_to(45.0, 55.0);
            pb.line_to(19.0, 55.0);
            pb.close();
            if let Some(path) = pb.finish() {
                let mut p = Paint::default();
                p.set_color(Color::from_rgba8(203, 213, 225, 215));
                p.anti_alias = true;
                pm.fill_path(&path, &p, FillRule::Winding, tf, None);
                let mut sp = Paint::default();
                sp.set_color(Color::from_rgba8(241, 245, 249, 240));
                sp.anti_alias = true;
                let mut st = Stroke::default();
                st.width = 1.8;
                pm.stroke_path(&path, &sp, &st, tf, None);
            }
            // 顶部桶口
            fill_rr(&mut pm, 11.0, 11.0, 42.0, 6.5, 3.2, Color::from_rgba8(226, 232, 240, 250));
            // 竖向纹理
            for x in [23.0, 31.0, 39.0] {
                fill_rr(&mut pm, x, 22.0, 2.4, 26.0, 1.2, Color::from_rgba8(100, 116, 139, 150));
            }
            // 绿色环保标点
            fill_rr(&mut pm, 25.0, 30.0, 14.0, 12.0, 6.0, Color::from_rgba8(16, 185, 129, 210));
            fill_rr(&mut pm, 28.5, 33.0, 7.0, 6.0, 3.0, Color::from_rgba8(226, 232, 240, 230));
        }
        BuiltinIcon::Folder => {
            // 后页签
            fill_rr(&mut pm, 6.0, 11.0, 24.0, 14.0, 4.0, Color::from_rgba8(217, 158, 36, 255));
            fill_rr(&mut pm, 6.0, 16.0, 52.0, 38.0, 5.0, Color::from_rgba8(217, 158, 36, 255));
            // 纸张夹层
            fill_rr(&mut pm, 11.0, 18.0, 42.0, 8.0, 2.0, Color::from_rgba8(248, 250, 252, 220));
            // 前页主体
            fill_rr(&mut pm, 6.0, 21.5, 52.0, 33.5, 5.0, Color::from_rgba8(250, 204, 72, 255));
            // 顶部高光条
            fill_rr(&mut pm, 8.0, 22.5, 48.0, 3.5, 1.5, Color::from_rgba8(254, 240, 138, 180));
        }
        BuiltinIcon::Document => {
            // 白纸主体
            fill_rr(&mut pm, 12.0, 7.0, 40.0, 50.0, 4.5, Color::from_rgba8(248, 250, 252, 255));
            stroke_rr(&mut pm, 12.0, 7.0, 40.0, 50.0, 4.5, Color::from_rgba8(148, 163, 184, 210), 1.4);
            // 顶部蓝色标题带
            fill_rr(&mut pm, 18.0, 15.0, 22.0, 5.0, 2.0, Color::from_rgba8(59, 130, 246, 255));
            // 文字横线
            for (y, w) in [(26.0, 28.0), (33.5, 28.0), (41.0, 22.0), (48.5, 16.0)] {
                fill_rr(&mut pm, 18.0, y, w, 3.2, 1.5, Color::from_rgba8(148, 163, 184, 220));
            }
        }
        BuiltinIcon::Code => {
            fill_rr(&mut pm, 7.0, 9.0, 50.0, 46.0, 9.0, Color::from_rgba8(24, 30, 44, 255));
            stroke_rr(&mut pm, 7.0, 9.0, 50.0, 46.0, 9.0, Color::from_rgba8(59, 130, 246, 220), 2.0);
            // 顶栏三点
            fill_rr(&mut pm, 13.0, 14.5, 4.0, 4.0, 2.0, Color::from_rgba8(248, 113, 113, 255));
            fill_rr(&mut pm, 20.0, 14.5, 4.0, 4.0, 2.0, Color::from_rgba8(251, 191, 36, 255));
            fill_rr(&mut pm, 27.0, 14.5, 4.0, 4.0, 2.0, Color::from_rgba8(52, 211, 153, 255));
            // 代码符号 < / >
            let mut pb = PathBuilder::new();
            pb.move_to(24.0, 28.0);
            pb.line_to(16.0, 36.0);
            pb.line_to(24.0, 44.0);
            pb.move_to(40.0, 28.0);
            pb.line_to(48.0, 36.0);
            pb.line_to(40.0, 44.0);
            pb.move_to(35.0, 26.0);
            pb.line_to(29.0, 46.0);
            if let Some(path) = pb.finish() {
                let mut p = Paint::default();
                p.set_color(Color::from_rgba8(96, 165, 250, 255));
                p.anti_alias = true;
                let mut st = Stroke::default();
                st.width = 3.2;
                pm.stroke_path(&path, &p, &st, tf, None);
            }
        }
        BuiltinIcon::Browser => {
            fill_rr(&mut pm, 8.0, 8.0, 48.0, 48.0, 24.0, Color::from_rgba8(37, 99, 235, 255));
            fill_rr(&mut pm, 15.0, 15.0, 34.0, 34.0, 17.0, Color::from_rgba8(56, 189, 248, 220));
            fill_rr(&mut pm, 22.0, 22.0, 20.0, 20.0, 10.0, Color::from_rgba8(248, 250, 252, 255));
            fill_rr(&mut pm, 26.5, 26.5, 11.0, 11.0, 5.5, Color::from_rgba8(37, 99, 235, 255));
        }
        BuiltinIcon::Notes => {
            fill_rr(&mut pm, 10.0, 8.0, 44.0, 48.0, 7.0, Color::from_rgba8(253, 224, 71, 255));
            fill_rr(&mut pm, 10.0, 8.0, 44.0, 11.0, 7.0, Color::from_rgba8(234, 179, 8, 255));
            for (y, w) in [(26.0, 30.0), (34.0, 28.0), (42.0, 20.0)] {
                fill_rr(&mut pm, 17.0, y, w, 3.2, 1.6, Color::from_rgba8(113, 63, 18, 170));
            }
        }
        BuiltinIcon::Media => {
            fill_rr(&mut pm, 8.0, 10.0, 48.0, 44.0, 10.0, Color::from_rgba8(30, 41, 59, 255));
            stroke_rr(&mut pm, 8.0, 10.0, 48.0, 44.0, 10.0, Color::from_rgba8(56, 189, 248, 220), 2.0);
            let mut pb = PathBuilder::new();
            pb.move_to(26.0, 21.0);
            pb.line_to(44.0, 32.0);
            pb.line_to(26.0, 43.0);
            pb.close();
            if let Some(path) = pb.finish() {
                let mut p = Paint::default();
                p.set_color(Color::from_rgba8(56, 189, 248, 255));
                p.anti_alias = true;
                pm.fill_path(&path, &p, FillRule::Winding, tf, None);
            }
        }
    }

    pm
}

/// 生成托盘/应用图标 HICON（active=true 翡翠绿盾标，active=false 冷静灰盾标）
pub fn create_tray_hicon(active: bool) -> HICON {
    let sz = 32u32;
    let mut pm = Pixmap::new(sz, sz).unwrap();
    let tf = Transform::identity();
    let bg = if active {
        Color::from_rgba8(16, 185, 129, 255)
    } else {
        Color::from_rgba8(100, 116, 139, 255)
    };
    if let Some(path) = rounded_rect_path(2.0, 2.0, 28.0, 28.0, 8.0) {
        let mut p = Paint::default();
        p.set_color(bg);
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    // 内层“屏幕叠加层”意象图标
    if let Some(path) = rounded_rect_path(7.0, 8.0, 14.0, 11.0, 2.5) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(255, 255, 255, 245));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    if let Some(path) = rounded_rect_path(12.0, 13.0, 13.0, 10.0, 2.5) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(15, 23, 42, 235));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    if let Some(path) = rounded_rect_path(13.5, 14.5, 10.0, 7.0, 1.5) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(186, 230, 253, 255));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }

    pixmap_to_hicon(&pm)
}

/// 生成 egui 窗口图标数据 (RGBA, width, height)
pub fn app_window_icon_rgba() -> (Vec<u8>, u32, u32) {
    let sz = 64u32;
    let mut pm = Pixmap::new(sz, sz).unwrap();
    let tf = Transform::from_scale(2.0, 2.0);
    if let Some(path) = rounded_rect_path(2.0, 2.0, 28.0, 28.0, 8.0) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(37, 99, 235, 255));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    if let Some(path) = rounded_rect_path(7.0, 8.0, 14.0, 11.0, 2.5) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(255, 255, 255, 245));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    if let Some(path) = rounded_rect_path(12.0, 13.0, 13.0, 10.0, 2.5) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(15, 23, 42, 235));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    if let Some(path) = rounded_rect_path(13.5, 14.5, 10.0, 7.0, 1.5) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(16, 185, 129, 255));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    // 解预乘回标准 RGBA
    let mut out = vec![0u8; (sz * sz * 4) as usize];
    for (i, px) in pm.pixels().iter().enumerate() {
        let a = px.alpha();
        if a == 0 {
            continue;
        }
        let c = px.demultiply();
        out[i * 4] = c.red();
        out[i * 4 + 1] = c.green();
        out[i * 4 + 2] = c.blue();
        out[i * 4 + 3] = a;
    }
    (out, sz, sz)
}

fn pixmap_to_hicon(pm: &Pixmap) -> HICON {
    use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, CreateDIBSection};
    let w = pm.width() as i32;
    let h = pm.height() as i32;
    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut core::ffi::c_void = null_mut();
        let hbm_color = CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if hbm_color.is_null() || bits.is_null() {
            return null_mut();
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for (i, px) in pm.pixels().iter().enumerate() {
            let c = px.demultiply();
            dst[i * 4] = c.blue();
            dst[i * 4 + 1] = c.green();
            dst[i * 4 + 2] = c.red();
            dst[i * 4 + 3] = px.alpha();
        }
        let hbm_mask = CreateBitmap(w, h, 1, 1, null_mut());
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&ii);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
        hicon
    }
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    if r <= 0.01 {
        let rect = Rect::from_xywh(x, y, w, h)?;
        return Some(PathBuilder::from_rect(rect));
    }
    let k = 0.55228475 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}
