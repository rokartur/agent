//! WebView2 has every voice of Windows, and WebKitGTK those it was built with: the page speaks with them itself.

#[tauri::command]
pub fn system_voices() {}

#[tauri::command]
pub fn system_voice_speak() {}

#[tauri::command]
pub fn system_voice_act() {}

pub fn stop(_: &str) {}
