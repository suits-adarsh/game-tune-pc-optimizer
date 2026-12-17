fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/gametune.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winres::WindowsResource::new();
        let icon_path = std::path::Path::new("assets/gametune.ico");
        if icon_path.exists() {
            res.set_icon("assets/gametune.ico");
        }
        res.set_manifest_file("app.manifest");
        if let Err(e) = res.compile() {
            panic!("winres failed to embed manifest/icon: {e}");
        }
        if let Ok(out_dir) = std::env::var("OUT_DIR") {
            let obj = std::path::Path::new(&out_dir).join("resource.o");
            if obj.exists() {
                println!("cargo:rustc-link-arg-bin=GameTune={}", obj.display());
            }
        }
    }
}
