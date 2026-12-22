use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/deskcloak.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir.join("assets").join("deskcloak.ico");
    if !ico_path.exists() {
        println!("cargo:warning=assets/deskcloak.ico not found; skipping EXE icon embedding");
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping EXE icon embedding");
        return;
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("deskcloak.rc");
    let res_path = out_dir.join("deskcloak.res");

    let ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.4.4".into());
    let mut parts = ver.split('.').map(|s| s.parse::<u16>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(4);
    let patch = parts.next().unwrap_or(4);
    let ico_escaped = ico_path.to_string_lossy().replace('\\', "\\\\");

    let rc_content = format!(
        r#"#pragma code_page(65001)
1 ICON "{ico_escaped}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "080404B0"
        BEGIN
            VALUE "CompanyName", "DeskCloak"
            VALUE "FileDescription", "DeskCloak - 录屏隐身假桌面"
            VALUE "FileVersion", "{major}.{minor}.{patch}.0"
            VALUE "InternalName", "DeskCloak"
            VALUE "LegalCopyright", "MIT License"
            VALUE "OriginalFilename", "DeskCloak.exe"
            VALUE "ProductName", "DeskCloak"
            VALUE "ProductVersion", "{major}.{minor}.{patch}.0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0804, 1200
    END
END
"#
    );

    fs::write(&rc_path, rc_content).expect("write deskcloak.rc");

    let status = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .expect("run rc.exe");

    if !status.success() {
        panic!("rc.exe failed with status: {status}");
    }

    println!("cargo:rustc-link-arg-bin=DeskCloak={}", res_path.display());
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }

    let kits_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_root) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}
