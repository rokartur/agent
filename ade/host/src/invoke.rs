//! What a command of the interface takes besides its own JSON: the host's handle and state, the window that calls, a
//! channel back to it, and bytes with their headers. The window's side manages the handle in Tauri.

use std::any::Any;

use serde::Serialize;
use tauri::ipc::{Channel as TauriChannel, CommandArg, CommandItem, InvokeBody, InvokeError, InvokeResponseBody};
use tauri::{Manager as _, Runtime};

use crate::shell::{AppHandle, Channel, State, Upload, Window};

fn host<R: Runtime>(command: &CommandItem<'_, R>) -> AppHandle {
    command.message.webview_ref().state::<AppHandle>().inner().clone()
}

impl<'de, R: Runtime> CommandArg<'de, R> for AppHandle {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        Ok(host(&command))
    }
}

impl<'de, R: Runtime, T: Send + Sync + 'static> CommandArg<'de, R> for State<'de, T> {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        Ok(host(&command).state())
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for Window {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        Ok(host(&command).caller(command.message.webview_ref().label()))
    }
}

impl<'de, R: Runtime, T: Serialize + Send + 'static> CommandArg<'de, R> for Channel<T> {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let channel = <TauriChannel as CommandArg<'de, R>>::from_command(command)?;
        Ok(Channel::new(move |value: T| body(value).is_ok_and(|body| channel.send(body).is_ok())))
    }
}

/// Bytes go as they are, everything else as JSON.
fn body<T: Serialize + 'static>(value: T) -> serde_json::Result<InvokeResponseBody> {
    let mut value = Some(value);
    match (&mut value as &mut dyn Any).downcast_mut::<Option<Vec<u8>>>() {
        Some(bytes) => Ok(InvokeResponseBody::Raw(bytes.take().unwrap_or_default())),
        None => serde_json::to_string(&value).map(InvokeResponseBody::Json),
    }
}

impl<'de, R: Runtime> CommandArg<'de, R> for Upload {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let InvokeBody::Raw(bytes) = command.message.payload() else {
            return Err(InvokeError::from(format!("{} takes bytes.", command.name)));
        };
        let headers = command.message.headers().iter();
        Ok(headers.filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?))).fold(Upload::new(bytes.clone()), |upload, (name, value)| upload.with(name, value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_stay_bytes_and_the_rest_is_json() {
        assert!(matches!(body(vec![1u8, 2]).unwrap(), InvokeResponseBody::Raw(bytes) if bytes == [1, 2]));
        assert!(matches!(body(vec!["a"]).unwrap(), InvokeResponseBody::Json(text) if text == r#"["a"]"#));
        assert!(matches!(body(()).unwrap(), InvokeResponseBody::Json(text) if text == "null"));
    }
}
