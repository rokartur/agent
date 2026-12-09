fn main() {
    // The Iconly icons come from a private submodule; a checkout without it builds with the kit's Lucide icons.
    println!("cargo:rustc-check-cfg=cfg(iconly)");
    println!("cargo:rerun-if-changed=assets/iconly");
    if std::path::Path::new("assets/iconly/Light").is_dir() {
        println!("cargo:rustc-cfg=iconly");
    }
    // macOS reads why an app uses the microphone and speech recognition from its Info.plist; until M8 bundles the app,
    // the bare binary carries the plist in its __TEXT,__info_plist section.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}/Info.plist", env!("CARGO_MANIFEST_DIR"));
    }
}
