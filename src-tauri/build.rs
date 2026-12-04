fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    #[cfg(target_os = "windows")]
    {
        let windows = tauri_build::WindowsAttributes::new()
            .app_manifest(include_str!("app.manifest"));
        let attributes = tauri_build::Attributes::new().windows_attributes(windows);
        tauri_build::try_build(attributes).expect("failed to run tauri-build");
    }
    #[cfg(not(target_os = "windows"))]
    tauri_build::build();
}
