fn main() {
    app_icons();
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
        // As much stack as macOS and Linux give the main thread: with the 1 MB of Windows a debug build overflows it in a
        // window's first frame.
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}

/// The rendered app icons without eyes, each by its name, for `ui::appearance::icons`.
fn app_icons() {
    println!("cargo:rerun-if-changed=assets/app-icons");
    let folder = std::path::absolute("assets/app-icons").expect("the icons' path");
    let mut files: Vec<_> = std::fs::read_dir(&folder).expect("the icons are there").map(|file| file.expect("an icon").path()).collect();
    files.retain(|file| file.extension().is_some_and(|extension| extension == "webp"));
    // By the name alone: a file's path sorts otherwise where one name starts another.
    files.sort_by_key(|file| file.file_stem().map(|name| name.to_owned()));
    let entry = |file: &std::path::PathBuf| format!("    ({:?}, include_bytes!({:?})),\n", file.file_stem().expect("a name").to_string_lossy(), file.to_string_lossy());
    let table = format!("static BODIES: &[(&str, &[u8])] = &[\n{}];\n", files.iter().map(entry).collect::<String>());
    std::fs::write(format!("{}/app_icons.rs", std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")), table).expect("the table is written");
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
