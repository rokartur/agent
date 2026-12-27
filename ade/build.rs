fn main() {
    // The Iconly icons come from a private submodule; a checkout without it builds with the kit's Lucide icons.
    println!("cargo:rustc-check-cfg=cfg(iconly)");
    println!("cargo:rerun-if-changed=assets/iconly");
    if std::path::Path::new("assets/iconly/Light").is_dir() {
        println!("cargo:rustc-cfg=iconly");
    }
    // macOS reads why an app uses the microphone and speech recognition from its Info.plist; outside Agent.app
    // the bare binary carries the plist in its __TEXT,__info_plist section.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}/Info.plist", env!("CARGO_MANIFEST_DIR"));
        dock_icon();
    }
    // gpui gives every window the icon with the number 1.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=Icon/export/windows.ico");
        let script = format!("{}/icon.rc", std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
        let icon = std::path::absolute("Icon/export/windows.ico").expect("the icon's path").to_string_lossy().replace('\\', "\\\\");
        std::fs::write(&script, format!("1 ICON \"{icon}\"\n")).expect("the resource script is written");
        embed_resource::compile(&script, embed_resource::NONE).manifest_optional().expect("the icon compiles");
    }
}

/// The bare binary's Dock icon: the AppIcon.icns package.sh puts in Agent.app. Skipped where only the Command Line
/// Tools are installed, which have no actool; the binary then keeps the generic icon.
fn dock_icon() {
    println!("cargo:rerun-if-changed=Icon/AppIcon.icon");
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let compiled = std::process::Command::new("xcrun")
        .args(["actool", "Icon/AppIcon.icon", "--compile", &out, "--platform", "macosx", "--minimum-deployment-target", "13.0"])
        .args(["--app-icon", "AppIcon", "--output-partial-info-plist", &format!("{out}/AppIcon.plist")])
        .output()
        .is_ok_and(|output| output.status.success());
    let icns = format!("{out}/AppIcon.icns");
    if compiled && std::path::Path::new(&icns).is_file() {
        println!("cargo:rustc-env=ADE_DOCK_ICON={icns}");
    }
}
