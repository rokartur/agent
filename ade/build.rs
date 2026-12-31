#[path = "src/commands.rs"]
mod commands;
#[path = "src/permissions.rs"]
mod permissions;

fn main() {
    let windows = tauri_build::WindowsAttributes::new().window_icon_path("Icon/export/windows.ico");
    let manifest = tauri_build::AppManifest::new().commands(permissions::NAMES);
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows).app_manifest(manifest)).expect("tauri-build");
    // The macro that puts the page into the binary does not watch its files.
    if !tauri_build::is_dev() {
        println!("cargo:rerun-if-changed=web/dist");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // macOS reads why an app uses the microphone and speech recognition from its Info.plist; outside Agent.app the
        // bare binary carries it in a section, which Tauri itself writes in a dev build.
        if !tauri_build::is_dev() {
            println!("cargo:rerun-if-changed=Info.plist");
            println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}/Info.plist", env!("CARGO_MANIFEST_DIR"));
        }
        dock_icon();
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
