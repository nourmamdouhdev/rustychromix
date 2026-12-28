//! Embeds the icon and version information, and copies the WebView2 loader:
//! the GNU toolchain links WebView2Loader dynamically, so the DLL has to sit
//! next to the executable.

use std::{env, fs, path::Path, process::Command};

const LOADER: &str = "vendor/WebView2Loader.dll";

fn embed_resources(out_dir: &str) {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION is set by cargo");
    let numbers = format!("{},0", version.replace('.', ","));
    let script = Path::new(out_dir).join("app.rc");
    let object = Path::new(out_dir).join("app.o");
    let text = format!(
        r#"1 ICON "assets/icon.ico"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Rustychromix"
      VALUE "ProductName", "Rustychromix"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "rustychromix.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    fs::write(&script, text).expect("OUT_DIR is writable");
    let status = Command::new("windres").arg(&script).arg(&object).status().expect("windres is part of MinGW-w64");
    assert!(status.success(), "windres failed");
    println!("cargo:rustc-link-arg-bins={}", object.display());
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={LOADER}");

    let out_dir = env::var("OUT_DIR").expect("OUT_DIR is set by cargo");
    embed_resources(&out_dir);
    let profile_dir = Path::new(&out_dir)
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
        .expect("OUT_DIR is inside <profile>/build");

    for dir in [profile_dir.to_path_buf(), profile_dir.join("deps")] {
        if dir.is_dir() {
            let target = dir.join("WebView2Loader.dll");
            if let Err(error) = fs::copy(LOADER, &target) {
                // Copying fails while the browser is running; an existing copy is fine.
                assert!(target.exists(), "cannot copy {LOADER}: {error}");
            }
        }
    }
}
