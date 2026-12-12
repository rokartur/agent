fn main() {
    // An app manifest makes the app's own commands go through the capabilities file like plugin commands do.
    let manifest = tauri_build::AppManifest::new().commands(&["version", "first_paint"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("tauri-build");
}
