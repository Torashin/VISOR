//! Embed the icon and version information in visor.exe, so Explorer, Task
//! Manager and Windows' Startup list show "VISOR" with its icon.
//!
//! The resource script is written here, with the version taken from
//! Cargo.toml, and compiled by `windres` (MinGW binutils, shipped with the
//! WinLibs toolchain this project builds with). Without `windres` the build
//! still succeeds, with a warning, and the exe simply has no icon.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/visor.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    // windres wants forward slashes, or doubled backslashes, in strings.
    let icon = manifest.join("assets").join("visor.ico");
    let icon = icon.to_string_lossy().replace('\\', "/");

    let rc = out.join("visor.rc");
    std::fs::write(&rc, resource_script(&icon, &version)).unwrap();
    let obj = out.join("visor-res.o");
    let status = Command::new("windres")
        .args(["-O", "coff", "-i"])
        .arg(&rc)
        .arg("-o")
        .arg(&obj)
        .status();
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", obj.display()),
        Ok(s) => println!("cargo:warning=windres failed ({s}); visor.exe will have no icon"),
        Err(e) => println!("cargo:warning=windres not found ({e}); visor.exe will have no icon"),
    }
}

/// Icon 1 is the one Explorer shows. FileDescription is what Task Manager
/// and the Startup list use as the app's name, so it is just "VISOR".
fn resource_script(icon: &str, version: &str) -> String {
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u16>().unwrap_or(0));
    let [major, minor, patch] = [(); 3].map(|_| parts.next().unwrap_or(0));
    format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "VISOR"
      VALUE "ProductName", "VISOR"
      VALUE "Comments", "Dims the monitor when nobody is at the desk"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "InternalName", "visor"
      VALUE "OriginalFilename", "visor.exe"
      VALUE "LegalCopyright", "Copyright (c) 2026 SirjohnQC, (c) 2026 Torashin. MIT License."
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}
