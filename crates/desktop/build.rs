fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let manifest_dir = std::path::PathBuf::from(
            std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"),
        );
        let icon_path = manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root not found")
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
        res.set("ProductName", "BoltDL");
        res.set("FileDescription", "BoltDL - Fast Native Rust Downloader");
        res.set("OriginalFilename", "BoltDL.exe");
        res.compile_for("boltdl")
            .expect("Failed to compile Windows icon resource");
    }
}
