//! Windows: ikonica (resurs 1 — GPUI je odatle učitava za prozor i taskbar)
//! i VERSIONINFO (naziv u Task Manager-u, Properties › Details).
//! Manifest (DPI, Common Controls) ugrađuje sam gpui (`windows-manifest`).

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/gsubtitler.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts = version.split(['.', '-']).map(|p| p.parse::<u16>().unwrap_or(0));
    let (major, minor, patch) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let icon = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("assets")
        .join("gsubtitler.ico");
    let icon = icon.display().to_string().replace('\\', "\\\\");

    // .rc se pravi ovde: rc.exe ne spaja susedne stringove, pa verzija ne može kroz makroe
    let rc = format!(
        r#"1 ICON "{icon}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "gSubtitler"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "gsubtitler"
      VALUE "LegalCopyright", "GPL-3.0-or-later"
      VALUE "OriginalFilename", "gsubtitler.exe"
      VALUE "ProductName", "gSubtitler"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let rc_path = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("gsubtitler.rc");
    std::fs::write(&rc_path, rc).unwrap();
    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
