fn main() {
    // An app manifest makes the app's own commands go through the capabilities file like plugin commands do.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "version",
        "launch",
        "first_paint",
        "mark",
        "finish_bench",
        "system_accent",
        "subscribe",
        "start_session",
        "send_prompt",
        "cancel_turn",
        "answer",
        "close_session",
        "term_open",
        "term_write",
        "term_close",
        "take_opened",
        "notify",
        "set_badge",
        "layout",
        "save_layout",
        "sessions",
        "pop_out",
        "working",
        "quit",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("tauri-build");
}
