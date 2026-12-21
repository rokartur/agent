#[path = "src/commands.rs"]
mod commands;
#[path = "src/permissions.rs"]
mod permissions;

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(permissions::NAMES);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("tauri-build");
}
