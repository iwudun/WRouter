//! exe 图标与版本资源（方案 20261219_02 §5.1）。
//!
//! 版本号仍由编译期环境变量 `WR_VERSION` 注入（唯一手改处是根 `package.json`，
//! 由 `scripts/{dev,build-desktop}.mjs` 传入），这里把它写进 Windows 的
//! `VERSIONINFO` 资源，资源管理器与安装器就能读到正确的版本。

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=WR_VERSION");

    #[cfg(windows)]
    windows_resource();
}

/// 把 `0.2.6` / `0.3.0-rc.1` 解析成 `FILEVERSION` 需要的四段数字。
#[cfg(windows)]
fn version_quad(version: &str) -> [u16; 4] {
    let mut parts = [0u16; 4];
    let core = version.split(['-', '+']).next().unwrap_or(version);
    for (slot, text) in parts.iter_mut().zip(core.split('.')) {
        *slot = text.parse().unwrap_or(0);
    }
    parts
}

#[cfg(windows)]
fn windows_resource() {
    use std::path::PathBuf;

    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let version = std::env::var("WR_VERSION").unwrap_or_else(|_| "0.0.0".to_owned());
    let [a, b, c, d] = version_quad(&version);
    let ico = manifest_dir.join("assets").join("icons").join("icon.ico");
    println!("cargo:rerun-if-changed={}", ico.display());

    // 图标路径写进 .rc 时要转义反斜杠。
    let ico_path = ico.to_string_lossy().replace('\\', "\\\\");
    let rc = format!(
        "1 ICON \"{ico_path}\"\r\n\
         1 VERSIONINFO\r\n\
         FILEVERSION {a},{b},{c},{d}\r\n\
         PRODUCTVERSION {a},{b},{c},{d}\r\n\
         FILEOS 0x40004\r\n\
         FILETYPE 0x1\r\n\
         BEGIN\r\n\
           BLOCK \"StringFileInfo\"\r\n\
           BEGIN\r\n\
             BLOCK \"040904b0\"\r\n\
             BEGIN\r\n\
               VALUE \"CompanyName\", \"WRouter\"\r\n\
               VALUE \"FileDescription\", \"WRouter\"\r\n\
               VALUE \"FileVersion\", \"{version}\"\r\n\
               VALUE \"InternalName\", \"wrouter-desktop\"\r\n\
               VALUE \"LegalCopyright\", \"MIT\"\r\n\
               VALUE \"OriginalFilename\", \"wrouter-desktop.exe\"\r\n\
               VALUE \"ProductName\", \"WRouter\"\r\n\
               VALUE \"ProductVersion\", \"{version}\"\r\n\
             END\r\n\
           END\r\n\
           BLOCK \"VarFileInfo\"\r\n\
           BEGIN\r\n\
             VALUE \"Translation\", 0x409, 1200\r\n\
           END\r\n\
         END\r\n"
    );
    let rc_path = out_dir.join("wrouter-desktop.rc");
    std::fs::write(&rc_path, rc).expect("写 .rc 失败");
    let _ = embed_resource::compile(&rc_path, embed_resource::NONE);
}
