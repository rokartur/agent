fn main() {
    // macOS reads why an app uses the microphone and speech recognition from its Info.plist; until M8 bundles the app,
    // the bare binary carries the plist in its __TEXT,__info_plist section.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}/Info.plist", env!("CARGO_MANIFEST_DIR"));
    }
}
