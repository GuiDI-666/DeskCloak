use crate::model::BuiltinIcon;
use crate::platform::{parse_linux_desktop_entry, parse_macos_info_plist};
use std::path::{Path, PathBuf};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect,
    SpreadMode, Stroke, Transform,
};
#[cfg(target_os = "windows")]
use tiny_skia::PremultipliedColorU8;

#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use std::ptr::{null, null_mut};
#[cfg(target_os = "windows")]
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetStockIconInfo, SHFILEINFOW, SHGFI_DISPLAYNAME, SHGFI_ICON,
    SHGFI_LARGEICON, SHGFI_SYSICONINDEX, SHGSI_ICON, SHGSI_LARGEICON, SHGSI_SYSICONINDEX,
    SHSTOCKICONINFO, SIID_APPLICATION, SIID_DESKTOPPC, SIID_DOCASSOC, SIID_DOCNOASSOC,
    SIID_FOLDER, SIID_RECYCLER, SIID_VIDEOFILES, SIID_WORLD,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetIconInfo, HICON, ICONINFO,
};

#[cfg(target_os = "windows")]
pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// =========================================================================
// 原生 Win32 文件选择框（OFN_NODEREFERENCELINKS）：选 .lnk 绝不解引用为目标 .exe！
// =========================================================================

#[cfg(target_os = "windows")]
#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: *mut c_void,
    h_instance: *mut c_void,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: isize,
    lpfn_hook: *const c_void,
    lp_template_name: *const u16,
    pv_reserved: *mut c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

#[cfg(target_os = "windows")]
#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
}

/// 打开原生 Win32 文件选择器，关闭快捷方式自动解引用（OFN_NODEREFERENCELINKS），
/// 默认直接打开用户真实桌面目录，选 .lnk 返回 .lnk 本身路径从而 100% 保留桌面实际名称和图标！
#[cfg(target_os = "windows")]
pub fn pick_shortcut_or_program_file(owner_hwnd: isize) -> Option<PathBuf> {
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_NODEREFERENCELINKS: u32 = 0x0010_0000;

    // Filter 格式：以 \0 分隔，双 \0 结尾
    let filter: Vec<u16> = "快捷方式与程序 (*.lnk;*.exe;*.url;*.ico;*.png)\0*.lnk;*.exe;*.url;*.ico;*.png;*.jpg;*.webp\0所有文件 (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title = to_wide_null("选择桌面快捷方式 (.lnk)、程序或图标（不会替换快捷方式原名）");
    let init_dir_wide = dirs::desktop_dir()
        .map(|d| to_wide_null(&d.to_string_lossy()))
        .unwrap_or_default();

    let mut file_buf = vec![0u16; 4096];
    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: owner_hwnd as *mut c_void,
        h_instance: null_mut(),
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: if init_dir_wide.is_empty() {
            null()
        } else {
            init_dir_wide.as_ptr()
        },
        lpstr_title: title.as_ptr(),
        flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_NODEREFERENCELINKS,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: null(),
        l_cust_data: 0,
        lpfn_hook: null(),
        lp_template_name: null(),
        pv_reserved: null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };

    unsafe {
        let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        if GetOpenFileNameW(&mut ofn) != 0 {
            let end = file_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(file_buf.len());
            if end > 0 {
                let s = String::from_utf16_lossy(&file_buf[..end]);
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
pub fn pick_shortcut_or_program_file(_owner_hwnd: isize) -> Option<PathBuf> {
    let mut dlg = rfd::FileDialog::new()
        .set_title("选择应用快捷方式 (.app / .desktop) 或图片图标")
        .add_filter(
            "快捷方式、应用与图片",
            &["app", "desktop", "png", "jpg", "jpeg", "webp", "ico", "bmp"],
        );
    if let Some(desktop) = dirs::desktop_dir() {
        dlg = dlg.set_directory(desktop);
    }
    dlg.pick_file()
}

// =========================================================================
// SHGetImageList (48×48 SHIL_EXTRALARGE) 高清原生系统图标提取
// =========================================================================

#[cfg(target_os = "windows")]
#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

// IID_IImageList = {46EB5926-582E-4017-9FDF-E8998DAA0950}
#[cfg(target_os = "windows")]
const IID_IIMAGELIST: Guid = Guid {
    data1: 0x46EB5926,
    data2: 0x582E,
    data3: 0x4017,
    data4: [0x9F, 0xDF, 0xE8, 0x99, 0x8D, 0xAA, 0x09, 0x50],
};

#[cfg(target_os = "windows")]
#[link(name = "shell32")]
extern "system" {
    fn SHGetImageList(i_image_list: i32, riid: *const Guid, ppv_obj: *mut *mut c_void) -> i32;
}

/// 通过系统 IImageList (SHIL_EXTRALARGE = 48x48) 按 sys_icon_index 提取真·Windows 11 高清 HICON
#[cfg(target_os = "windows")]
unsafe fn get_extralarge_hicon_by_index(sys_index: i32) -> HICON {
    if sys_index < 0 {
        return null_mut();
    }
    let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    // SHIL_EXTRALARGE = 2 (48x48，与 Windows 桌面中等图标像素级 1:1 匹配)
    let mut obj: *mut c_void = null_mut();
    let hr = SHGetImageList(2, &IID_IIMAGELIST, &mut obj);
    if hr != 0 || obj.is_null() {
        return null_mut();
    }

    // IImageList COM vtable:
    // 0: QueryInterface, 1: AddRef, 2: Release, ..., 10: GetIcon(this, i, flags, *mut HICON)
    let vtbl = *(obj as *const *const usize);
    let get_icon: extern "system" fn(*mut c_void, i32, u32, *mut HICON) -> i32 =
        std::mem::transmute(*vtbl.add(10));
    let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));

    let mut hicon: HICON = null_mut();
    // ILD_TRANSPARENT = 0x0000_0001
    let hr_ic = get_icon(obj, sys_index, 0x0000_0001, &mut hicon);
    release(obj);
    if hr_ic == 0 {
        hicon
    } else {
        null_mut()
    }
}

/// 严格按 Windows 桌面实际展示规则解析名称：
/// - .lnk / .url 快捷方式：取 Shell 显示名（含 desktop.ini 本地化名），剥离 .lnk/.url 后缀，绝不变成目标 exe 名！
/// - 文件夹 / 普通文件：取 Shell 显示名（含系统中文别名），.exe 自动去扩展名更贴近桌面快捷方式习惯
pub fn resolve_desktop_display_name(path: &str, shell_display_name: Option<&str>) -> String {
    // 同时兼容 Windows `\` 与 POSIX `/` 路径分隔符，确保跨平台导入与单测行为一致
    let basename = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let p = Path::new(basename);
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let stem = p
        .file_stem()
        .or_else(|| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("文件")
        .trim()
        .to_string();

    let raw = shell_display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| stem.clone());

    if ext == "lnk" || ext == "url" || ext == "desktop" || ext == "app" {
        // 如果系统显示了扩展名，剥离 .lnk/.url/.desktop/.app 后缀，保留真实桌面名称
        let stripped = strip_ext_case_insensitive(&raw, &format!(".{ext}"));
        if stripped.is_empty() {
            stem
        } else {
            stripped
        }
    } else if ext == "exe" {
        let stripped = strip_ext_case_insensitive(&raw, ".exe");
        if stripped.is_empty() {
            stem
        } else {
            stripped
        }
    } else {
        raw
    }
}

fn strip_ext_case_insensitive(s: &str, suffix: &str) -> String {
    let sl = s.to_ascii_lowercase();
    let sufl = suffix.to_ascii_lowercase();
    if sl.ends_with(&sufl) && s.len() > suffix.len() {
        s[..s.len() - suffix.len()].trim().to_string()
    } else {
        s.trim().to_string()
    }
}

/// 从任意本地文件（.lnk / .exe / .ico / 文件夹 / 图片）提取与 Windows 桌面一致的显示名与高清 48×48 RGBA 图标
pub fn extract_file_icon_rgba(path: &str) -> Option<(u32, u32, Vec<u8>, String)> {
    let p = Path::new(path);
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "ico") {
        if let Ok(img) = crate::renderer::decode_image_by_magic(path) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let name = resolve_desktop_display_name(path, None);
            return Some((w, h, rgba.into_raw(), name));
        }
    }

    // Linux Freedesktop .desktop 快捷方式：全平台可读 Name[zh_CN] 与 Icon 图标
    if ext == "desktop" {
        if let Ok(content) = std::fs::read_to_string(p) {
            let (name_opt, icon_opt) = parse_linux_desktop_entry(&content);
            let display = resolve_desktop_display_name(path, name_opt.as_deref());
            if let Some(icon_ref) = icon_opt {
                if let Some((w, h, rgba)) = resolve_unix_icon_rgba(&icon_ref) {
                    return Some((w, h, rgba, display));
                }
            }
            let pm = render_fallback_vector_icon(BuiltinIcon::Code, 48);
            return Some((pm.width(), pm.height(), pixmap_to_straight_rgba(&pm), display));
        }
    }

    // macOS .app 应用包：解析 Contents/Info.plist 的 CFBundleDisplayName 与资源图标
    if ext == "app" {
        let plist_path = p.join("Contents").join("Info.plist");
        if let Ok(xml) = std::fs::read_to_string(&plist_path) {
            let (name_opt, icon_opt) = parse_macos_info_plist(&xml);
            let display = resolve_desktop_display_name(path, name_opt.as_deref());
            if let Some(icon_name) = icon_opt {
                let res_dir = p.join("Contents").join("Resources");
                for cand in [
                    res_dir.join(&icon_name),
                    res_dir.join(format!("{icon_name}.png")),
                ] {
                    if cand.exists() {
                        if let Ok(img) = crate::renderer::decode_image_by_magic(&cand.to_string_lossy())
                        {
                            let rgba = img.to_rgba8();
                            let (w, h) = rgba.dimensions();
                            return Some((w, h, rgba.into_raw(), display));
                        }
                    }
                }
            }
            let pm = render_fallback_vector_icon(BuiltinIcon::Code, 48);
            return Some((pm.width(), pm.height(), pixmap_to_straight_rgba(&pm), display));
        }
    }

    #[cfg(target_os = "windows")]
    {
        extract_windows_shell_icon_rgba(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let display = resolve_desktop_display_name(path, None);
        let pm = render_fallback_vector_icon(BuiltinIcon::Document, 48);
        Some((pm.width(), pm.height(), pixmap_to_straight_rgba(&pm), display))
    }
}

fn pixmap_to_straight_rgba(pm: &Pixmap) -> Vec<u8> {
    let mut out = vec![0u8; (pm.width() * pm.height() * 4) as usize];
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
    out
}

fn resolve_unix_icon_rgba(icon_ref: &str) -> Option<(u32, u32, Vec<u8>)> {
    let direct = Path::new(icon_ref);
    if direct.is_absolute() && direct.exists() {
        if let Ok(img) = crate::renderer::decode_image_by_magic(icon_ref) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            return Some((w, h, rgba.into_raw()));
        }
    }
    let mut search_dirs: Vec<PathBuf> = vec![
        PathBuf::from("/usr/share/pixmaps"),
        PathBuf::from("/usr/share/icons/hicolor/64x64/apps"),
        PathBuf::from("/usr/share/icons/hicolor/48x48/apps"),
        PathBuf::from("/usr/share/icons/hicolor/128x128/apps"),
        PathBuf::from("/usr/share/icons/hicolor/256x256/apps"),
    ];
    if let Some(data_dir) = dirs::data_local_dir() {
        search_dirs.push(data_dir.join("icons/hicolor/64x64/apps"));
        search_dirs.push(data_dir.join("icons/hicolor/48x48/apps"));
    }
    for dir in search_dirs {
        let cand = dir.join(format!("{icon_ref}.png"));
        if cand.exists() {
            if let Ok(img) = crate::renderer::decode_image_by_magic(&cand.to_string_lossy()) {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                return Some((w, h, rgba.into_raw()));
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn extract_windows_shell_icon_rgba(path: &str) -> Option<(u32, u32, Vec<u8>, String)> {
    unsafe {
        let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let wide = to_wide_null(path);

        // 1. 取系统 ImageList 索引 + Windows 桌面真实显示名称
        let mut shfi_idx: SHFILEINFOW = std::mem::zeroed();
        let res_idx = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut shfi_idx,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | SHGFI_DISPLAYNAME,
        );

        let shell_name = if res_idx != 0 {
            let end = shfi_idx
                .szDisplayName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(shfi_idx.szDisplayName.len());
            let s = String::from_utf16_lossy(&shfi_idx.szDisplayName[..end]);
            if s.trim().is_empty() {
                None
            } else {
                Some(s)
            }
        } else {
            None
        };
        let display_name = resolve_desktop_display_name(path, shell_name.as_deref());

        // 优先从 SHIL_EXTRALARGE (48×48) 取超清桌面图标
        if res_idx != 0 {
            let hicon_xl = get_extralarge_hicon_by_index(shfi_idx.iIcon);
            if !hicon_xl.is_null() {
                let converted = hicon_to_rgba(hicon_xl);
                DestroyIcon(hicon_xl);
                if let Some((w, h, rgba)) = converted {
                    return Some((w, h, rgba, display_name));
                }
            }
        }

        // 回退标准 SHGFI_ICON | SHGFI_LARGEICON (32×32)
        let mut shfi: SHFILEINFOW = std::mem::zeroed();
        let res = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut shfi,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || shfi.hIcon.is_null() {
            return None;
        }
        let converted = hicon_to_rgba(shfi.hIcon);
        DestroyIcon(shfi.hIcon);
        converted.map(|(w, h, rgba)| (w, h, rgba, display_name))
    }
}

/// 直接提取 Windows 11 系统原生高清内置图标（与真实桌面的此电脑/回收站/文件夹等 100% 一致！）
#[cfg(target_os = "windows")]
fn extract_native_windows_builtin_rgba(icon: BuiltinIcon) -> Option<(u32, u32, Vec<u8>)> {
    // 对浏览器、记事本、终端优先尝试提取系统真实程序图标，使视觉 100% 原生
    let exe_candidates: &[&str] = match icon {
        BuiltinIcon::Browser => &[
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ],
        BuiltinIcon::Notes => &[r"C:\Windows\System32\notepad.exe"],
        BuiltinIcon::Code => &[
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            r"C:\Windows\System32\cmd.exe",
        ],
        _ => &[],
    };
    for candidate in exe_candidates {
        if Path::new(candidate).exists() {
            if let Some((w, h, rgba, _)) = extract_file_icon_rgba(candidate) {
                return Some((w, h, rgba));
            }
        }
    }

    let siid = match icon {
        BuiltinIcon::ThisPc => SIID_DESKTOPPC,
        BuiltinIcon::RecycleBin => SIID_RECYCLER,
        BuiltinIcon::Folder => SIID_FOLDER,
        BuiltinIcon::Document => SIID_DOCASSOC,
        BuiltinIcon::Code => SIID_APPLICATION,
        BuiltinIcon::Browser => SIID_WORLD,
        BuiltinIcon::Notes => SIID_DOCNOASSOC,
        BuiltinIcon::Media => SIID_VIDEOFILES,
    };

    unsafe {
        let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut info: SHSTOCKICONINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHSTOCKICONINFO>() as u32;

        // 优先通过 SHGSI_SYSICONINDEX + SHIL_EXTRALARGE 拿 48×48 超清原生 Windows 11 图标
        if SHGetStockIconInfo(siid, SHGSI_SYSICONINDEX, &mut info) == 0 {
            let hicon_xl = get_extralarge_hicon_by_index(info.iSysImageIndex);
            if !hicon_xl.is_null() {
                let res = hicon_to_rgba(hicon_xl);
                DestroyIcon(hicon_xl);
                if res.is_some() {
                    return res;
                }
            }
        }

        // 回退标准 SHGSI_ICON | SHGSI_LARGEICON
        let mut info2: SHSTOCKICONINFO = std::mem::zeroed();
        info2.cbSize = std::mem::size_of::<SHSTOCKICONINFO>() as u32;
        if SHGetStockIconInfo(siid, SHGSI_ICON | SHGSI_LARGEICON, &mut info2) == 0
            && !info2.hIcon.is_null()
        {
            let res = hicon_to_rgba(info2.hIcon);
            DestroyIcon(info2.hIcon);
            return res;
        }
    }
    None
}

#[cfg(target_os = "windows")]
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
                biHeight: -(h as i32),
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
                let has_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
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

#[cfg(target_os = "windows")]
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

/// 获取内置预置假桌面图标：Windows 优先 100% 原生系统高清图标，其他平台使用高清矢量图标
pub fn render_builtin_icon(icon: BuiltinIcon, size: u32) -> Pixmap {
    #[cfg(target_os = "windows")]
    if let Some((w, h, rgba)) = extract_native_windows_builtin_rgba(icon) {
        if let Some(pm) = rgba_to_premul_pixmap(w, h, &rgba) {
            return pm;
        }
    }
    render_fallback_vector_icon(icon, size)
}

fn render_fallback_vector_icon(icon: BuiltinIcon, size: u32) -> Pixmap {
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
            let stroke = Stroke {
                width: lw,
                ..Default::default()
            };
            pm.stroke_path(&path, &paint, &stroke, tf, None);
        }
    };

    match icon {
        BuiltinIcon::ThisPc => {
            fill_rr(&mut pm, 26.0, 46.0, 12.0, 7.0, 1.5, Color::from_rgba8(148, 163, 184, 255));
            fill_rr(&mut pm, 18.0, 52.0, 28.0, 4.5, 2.2, Color::from_rgba8(203, 213, 225, 255));
            fill_rr(&mut pm, 6.0, 8.0, 52.0, 38.0, 5.0, Color::from_rgba8(226, 232, 240, 255));
            fill_rr(&mut pm, 9.5, 11.5, 45.0, 31.0, 2.5, Color::from_rgba8(37, 99, 235, 255));
        }
        BuiltinIcon::RecycleBin => {
            fill_rr(&mut pm, 14.0, 16.0, 36.0, 39.0, 4.0, Color::from_rgba8(203, 213, 225, 220));
            fill_rr(&mut pm, 11.0, 11.0, 42.0, 6.5, 3.2, Color::from_rgba8(226, 232, 240, 250));
        }
        BuiltinIcon::Folder => {
            fill_rr(&mut pm, 6.0, 11.0, 24.0, 14.0, 4.0, Color::from_rgba8(217, 158, 36, 255));
            fill_rr(&mut pm, 6.0, 18.0, 52.0, 36.0, 5.0, Color::from_rgba8(250, 204, 72, 255));
        }
        BuiltinIcon::Document => {
            fill_rr(&mut pm, 12.0, 7.0, 40.0, 50.0, 4.5, Color::from_rgba8(248, 250, 252, 255));
            stroke_rr(&mut pm, 12.0, 7.0, 40.0, 50.0, 4.5, Color::from_rgba8(148, 163, 184, 210), 1.4);
        }
        BuiltinIcon::Code => {
            fill_rr(&mut pm, 7.0, 9.0, 50.0, 46.0, 9.0, Color::from_rgba8(24, 30, 44, 255));
            stroke_rr(&mut pm, 7.0, 9.0, 50.0, 46.0, 9.0, Color::from_rgba8(59, 130, 246, 220), 2.0);
        }
        BuiltinIcon::Browser => {
            fill_rr(&mut pm, 8.0, 8.0, 48.0, 48.0, 24.0, Color::from_rgba8(37, 99, 235, 255));
            fill_rr(&mut pm, 16.0, 16.0, 32.0, 32.0, 16.0, Color::from_rgba8(56, 189, 248, 220));
        }
        BuiltinIcon::Notes => {
            fill_rr(&mut pm, 10.0, 8.0, 44.0, 48.0, 7.0, Color::from_rgba8(253, 224, 71, 255));
        }
        BuiltinIcon::Media => {
            fill_rr(&mut pm, 8.0, 10.0, 48.0, 44.0, 10.0, Color::from_rgba8(30, 41, 59, 255));
        }
    }
    pm
}

/// 生成托盘/应用图标 HICON（active=true 翡翠绿盾标，active=false 冷静灰盾标）
#[cfg(target_os = "windows")]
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

/// 渲染 DeskCloak 统一高精度品牌图标（双层隐身桌面徽标，支持 16..=256 任意分辨率）
pub fn render_app_icon_pixmap(sz: u32) -> Pixmap {
    let mut pm = Pixmap::new(sz, sz).unwrap();
    let s = sz as f32 / 64.0;
    let tf = Transform::from_scale(s, s);

    // 1. 圆角方圆底板（深靛蓝 → 皇家蓝对角渐变，Win11 应用图标标准留白比例）
    if let Some(path) = rounded_rect_path(3.0, 3.0, 58.0, 58.0, 15.0) {
        let mut p = Paint::default();
        if let Some(grad) = LinearGradient::new(
            Point::from_xy(4.0, 4.0),
            Point::from_xy(60.0, 60.0),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(37, 99, 235, 255)),
                GradientStop::new(0.55, Color::from_rgba8(29, 78, 216, 255)),
                GradientStop::new(1.0, Color::from_rgba8(15, 23, 42, 255)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            p.shader = grad;
        } else {
            p.set_color(Color::from_rgba8(37, 99, 235, 255));
        }
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }

    // 2. 顶部内高光描边（微弱玻璃质感）
    if let Some(path) = rounded_rect_path(4.0, 4.0, 56.0, 56.0, 14.0) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(255, 255, 255, 42));
        p.anti_alias = true;
        let st = Stroke {
            width: 1.4,
            ..Default::default()
        };
        pm.stroke_path(&path, &p, &st, tf, None);
    }

    // 3. 后层：真实桌面磨砂白窗（带左上角两颗微缩图标暗示“原生桌面”）
    if let Some(path) = rounded_rect_path(11.5, 13.5, 29.0, 22.0, 4.8) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(248, 250, 252, 240));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    for iy in [17.2_f32, 24.0_f32] {
        if let Some(path) = rounded_rect_path(15.0, iy, 4.4, 4.4, 1.2) {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(96, 165, 250, 230));
            p.anti_alias = true;
            pm.fill_path(&path, &p, FillRule::Winding, tf, None);
        }
    }

    // 4. 前层投影 + 曜石黑监视器外框（代表录屏端采集到的假桌面隐身层）
    if let Some(path) = rounded_rect_path(22.5, 25.5, 31.0, 24.5, 5.8) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(2, 6, 23, 125));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }
    if let Some(path) = rounded_rect_path(21.5, 23.5, 31.0, 24.5, 5.8) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(11, 18, 32, 248));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }

    // 5. 前层翡翠绿渐变隐身屏幕
    if let Some(path) = rounded_rect_path(24.5, 26.5, 25.0, 18.5, 3.6) {
        let mut p = Paint::default();
        if let Some(grad) = LinearGradient::new(
            Point::from_xy(24.5, 26.5),
            Point::from_xy(49.5, 45.0),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(52, 211, 153, 255)),
                GradientStop::new(1.0, Color::from_rgba8(5, 150, 105, 255)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            p.shader = grad;
        } else {
            p.set_color(Color::from_rgba8(16, 185, 129, 255));
        }
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }

    // 6. 假桌面右上角微缩时钟胶囊（极简高识别度细节）
    if let Some(path) = rounded_rect_path(38.0, 29.5, 8.8, 4.0, 1.8) {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(255, 255, 255, 215));
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, tf, None);
    }

    pm
}

/// 生成 egui 窗口图标数据 (RGBA, width, height)
pub fn app_window_icon_rgba() -> (Vec<u8>, u32, u32) {
    let sz = 64u32;
    let pm = render_app_icon_pixmap(sz);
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

/// 将指定分辨率列表编码为标准 Windows 多尺寸 PNG-in-ICO 字节流
#[cfg(test)]
pub fn encode_app_ico_bytes(sizes: &[u32]) -> Vec<u8> {
    let mut pngs: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let pm = render_app_icon_pixmap(sz);
        let mut rgba = vec![0u8; (sz * sz * 4) as usize];
        for (i, px) in pm.pixels().iter().enumerate() {
            let a = px.alpha();
            if a == 0 {
                continue;
            }
            let c = px.demultiply();
            rgba[i * 4] = c.red();
            rgba[i * 4 + 1] = c.green();
            rgba[i * 4 + 2] = c.blue();
            rgba[i * 4 + 3] = a;
        }
        let img = image::RgbaImage::from_raw(sz, sz, rgba).unwrap();
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        pngs.push((sz, buf.into_inner()));
    }

    let count = pngs.len() as u16;
    let mut out = Vec::new();
    // ICONDIR header (6 bytes)
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = ICO
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + 16u32 * (count as u32);
    for (sz, data) in &pngs {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(dim); // width
        out.push(dim); // height
        out.push(0); // color palette
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // color planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &pngs {
        out.extend_from_slice(data);
    }
    out
}

#[cfg(target_os = "windows")]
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
    let k = 0.552_284_8 * r;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn test_native_windows_builtin_icons_extract_48px() {
        for icon in [
            BuiltinIcon::ThisPc,
            BuiltinIcon::RecycleBin,
            BuiltinIcon::Folder,
            BuiltinIcon::Document,
        ] {
            let (w, h, rgba) =
                extract_native_windows_builtin_rgba(icon).expect("native windows icon");
            assert!(w >= 32 && h >= 32, "icon {:?} too small: {}x{}", icon, w, h);
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
                "icon {:?} fully transparent",
                icon
            );
        }
    }

    #[test]
    fn test_resolve_lnk_display_name_preserves_desktop_name() {
        assert_eq!(
            resolve_desktop_display_name(r"C:\Users\Demo\Desktop\微信.lnk", Some("微信.lnk")),
            "微信"
        );
        assert_eq!(
            resolve_desktop_display_name(r"C:\Users\Demo\Desktop\剪映专业版.lnk", Some("剪映专业版")),
            "剪映专业版"
        );
        assert_eq!(
            resolve_desktop_display_name(r"C:\Users\Demo\Desktop\Google Chrome.LNK", None),
            "Google Chrome"
        );
        assert_eq!(
            resolve_desktop_display_name(r"C:\Tools\OBS.exe", Some("OBS.exe")),
            "OBS"
        );
        assert_eq!(
            resolve_desktop_display_name("/Applications/WeChat.app", Some("微信.app")),
            "微信"
        );
        assert_eq!(
            resolve_desktop_display_name("/home/user/Desktop/code.desktop", Some("VS Code.desktop")),
            "VS Code"
        );
    }

    #[test]
    fn test_app_icon_and_ico_asset() {
        let (rgba, w, h) = app_window_icon_rgba();
        assert_eq!((w, h), (64, 64));
        assert!(rgba.as_chunks::<4>().0.iter().any(|px| px[3] == 255));

        let ico_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("deskcloak.ico");

        if std::env::var("DESKCLOAK_REGEN_ICO").is_ok() {
            if let Some(parent) = ico_path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            let bytes = encode_app_ico_bytes(&[16, 24, 32, 48, 64, 128, 256]);
            std::fs::write(&ico_path, &bytes).unwrap();
            if let Ok(preview_path) = std::env::var("DESKCLOAK_PREVIEW_PNG") {
                let pm = render_app_icon_pixmap(256);
                let mut out = vec![0u8; (256 * 256 * 4) as usize];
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
                let img = image::RgbaImage::from_raw(256, 256, out).unwrap();
                img.save(preview_path).unwrap();
            }
        }

        let ico_bytes = std::fs::read(&ico_path).expect("assets/deskcloak.ico must exist");
        assert!(ico_bytes.len() > 1000, "ico file unexpectedly small");
        assert_eq!(&ico_bytes[0..6], &[0, 0, 1, 0, 7, 0], "valid 7-size ICO header");
    }
}
