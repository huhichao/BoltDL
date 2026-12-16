use std::fs;
use std::path::{Path, PathBuf};

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_posix = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((rel_posix, path));
            }
        }
    }
}

fn generate_embedded_extension(workspace_root: &Path) {
    let ext_dir = workspace_root
        .join("extension")
        .join(".output")
        .join("chrome-mv3");
    let manifest_path = ext_dir.join("manifest.json");

    println!("cargo:rerun-if-changed={}", ext_dir.display());
    println!("cargo:rerun-if-changed={}", manifest_path.display());

    let mut files = Vec::new();
    if manifest_path.is_file() {
        collect_files(&ext_dir, &ext_dir, &mut files);
    }

    let mut code = String::from("pub const EMBEDDED_EXTENSION_FILES: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in &files {
        println!("cargo:rerun-if-changed={}", abs.display());
        let abs_str = abs.to_string_lossy();
        code.push_str(&format!(
            "    ({rel:?}, include_bytes!({abs_str:?})),\n"
        ));
    }
    code.push_str("];\n");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
    fs::write(out_dir.join("embedded_extension.rs"), code)
        .expect("Failed to write embedded_extension.rs");
}

fn main() {
    let manifest_dir = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"),
    );
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root not found");

    generate_embedded_extension(workspace_root);

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon_path = workspace_root
            .join("assets")
            .join("logo")
            .join("dist")
            .join("desktop")
            .join("boltdl.ico");
        assert!(
            icon_path.is_file(),
            "Windows icon file not found at {}",
            icon_path.display()
        );
        println!("cargo:rerun-if-changed={}", icon_path.display());

        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id(
            icon_path.to_str().expect("icon path must be valid UTF-8"),
            "1",
        );
        let tray_path = icon_path.with_file_name("boltdl-tray.ico");
        println!("cargo:rerun-if-changed={}", tray_path.display());
        res.set_icon_with_id(tray_path.to_str().expect("invalid tray icon path"), "2");
        res.set("ProductName", "BoltDL");
        res.set("FileDescription", "BoltDL - Fast Native Rust Downloader");
        res.set("OriginalFilename", "BoltDL.exe");
        res.set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="0.3.2.0" processorArchitecture="*" name="com.boltdl.desktop" type="win32"/>
  <description>BoltDL - Fast Native Rust Downloader</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>"#,
        );
        res.compile_for("boltdl")
            .expect("Failed to compile Windows icon resource");
    }
}
