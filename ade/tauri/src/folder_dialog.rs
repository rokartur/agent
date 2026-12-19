//! The native directory picker owned by the webview that requested it.
use cef::*;
use tauri::WebviewWindow;

wrap_run_file_dialog_callback! {
    struct FolderPicked { result: async_channel::Sender<Option<String>> }
    impl RunFileDialogCallback {
        fn on_file_dialog_dismissed(&self, file_paths: Option<&mut CefStringList>) {
            let folder = file_paths.and_then(|paths| std::mem::take(paths).into_iter().next());
            let _ = self.result.try_send(folder);
        }
    }
}

pub async fn pick(window: &WebviewWindow) -> Result<Option<String>, String> {
    let (result, picked) = async_channel::bounded(1);
    window
        .with_webview(move |webview| {
            if let Some(host) = webview.downcast_ref::<tauri_runtime_cef::Webview>().and_then(|view| view.browser().host()) {
                // CEF reads the filter list even for a directory-only dialog.
                host.run_file_dialog(FileDialogMode::OPEN_FOLDER, Some(&CefString::from("Use this folder")), None, Some(&mut CefStringList::new()), Some(&mut FolderPicked::new(result)));
            }
        })
        .map_err(|error| error.to_string())?;
    picked.recv().await.map_err(|_| "The folder picker could not open".to_string())
}
