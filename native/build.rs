// Windows executable icon, PE version metadata, and DPI/asInvoker manifest.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=../src-tauri/app.manifest");
    #[cfg(target_os = "windows")]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
            return;
        }
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Music Player");
        res.set("FileDescription", "Music Player");
        res.set("InternalName", "music-player");
        res.set("OriginalFilename", "music-player.exe");
        res.set("LegalCopyright", "Copyright (c) 2026 Music Player");
        if let Ok(manifest) = std::fs::read_to_string("../src-tauri/app.manifest") {
            res.set_manifest(&manifest);
        }
        if let Err(err) = res.compile() {
            println!("cargo:warning=Windows resources skipped: {err}");
        }
    }
}
