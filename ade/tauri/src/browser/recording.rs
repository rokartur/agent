//! Pointer positions for an explicitly recorded tab. The isolated world keeps
//! only the latest coordinates and expires even if the owning window closes.
use super::{Browsers, Webview, own_window, tab_of};
use serde_json::{Value, json};
use std::io::Write;
use tauri::State;

const POINTER: &str = r#"function(active) {
  const key = Symbol.for("ade.recordPointer");
  let state = globalThis[key];
  if (!active) {
    state?.stop();
    return null;
  }
  if (!state) {
    const controller = new AbortController();
    const options = {capture:true, passive:true, signal:controller.signal};
    state = globalThis[key] = {point:null, click:null, stop() {
      controller.abort();
      clearTimeout(this.timer);
      delete globalThis[key];
    }};
    const move = event => {
      if (!event.isTrusted) return;
      state.point = [event.clientX / innerWidth, event.clientY / innerHeight];
      if (event.type === "pointerdown") state.click = {point:state.point, time:performance.now()};
    };
    addEventListener("pointermove",move,options);
    addEventListener("pointerdown",move,options);
    addEventListener("pointerout",e=>{ if (!e.relatedTarget) state.point=null; },options);
  }
  clearTimeout(state.timer);
  state.timer = setTimeout(()=>state.stop(),3000);
  return {point:state.point, click:state.click && performance.now()-state.click.time < 500 ? state.click.point : null};
}"#;

#[tauri::command]
pub async fn browser_record_pointer(webview: Webview, browsers: State<'_, Browsers>, id: String, active: bool) -> Result<Value, String> {
    let (tab, child) = tab_of(&webview, &browsers, &id)?;
    let tree = tab.cdp.call(&child, "Page.getFrameTree", json!({})).await?;
    let frame = tree["frameTree"]["frame"]["id"].as_str().ok_or("The page has no frame.")?;
    let world = tab.cdp.call(&child, "Page.createIsolatedWorld", json!({"frameId":frame,"worldName":"ade-record-pointer"})).await?;
    let context = world["executionContextId"].as_i64().ok_or("The page is not ready.")?;
    let result = tab.cdp.call(&child, "Runtime.callFunctionOn", json!({"functionDeclaration":POINTER,"executionContextId":context,"arguments":[{"value":active}],"returnByValue":true})).await?;
    Ok(result["result"]["value"].clone())
}

pub(super) fn save(folder: &std::path::Path, bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > 64 * 1024 * 1024 || !bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) || !bytes.windows(4).any(|w| w == [0x1f, 0x43, 0xb6, 0x75]) {
        return Err("The recording has no video frames or exceeds 64 MiB.".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut file = tempfile::Builder::new().prefix("Agent-recording-").suffix(".webm").tempfile_in(folder).map_err(|e| e.to_string())?;
    file.write_all(bytes).and_then(|_| file.as_file().sync_all()).map_err(|e| e.to_string())?;
    let (_, path) = file.keep().map_err(|e| e.error.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn save_browser_recording(webview: Webview, request: tauri::ipc::Request) -> Result<String, String> {
    own_window(&webview)?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("The recording must contain video data.".into()) };
    save(&crate::media::download_folder()?, bytes)
}

#[tauri::command]
pub fn reveal_browser_recording(webview: Webview, path: String) -> Result<(), String> {
    own_window(&webview)?;
    let file = std::path::Path::new(&path);
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if file.parent() != Some(crate::media::download_folder()?.as_path()) || !name.starts_with("Agent-recording-") || !name.ends_with(".webm") || file.is_symlink() || !file.is_file() {
        return Err("The recording is no longer in Downloads.".into());
    }
    crate::media::open_target(file.as_os_str(), true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn empty_or_header_only_capture_creates_no_file() {
        let dir = tempfile::tempdir().unwrap();
        for bytes in [&[][..], &[0x1a, 0x45, 0xdf, 0xa3][..]] {
            assert!(super::save(dir.path(), bytes).is_err());
        }
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
}
