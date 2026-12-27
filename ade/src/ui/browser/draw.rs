//! Drawing on a picture of the page before it goes to the message. The dialog is the files' (`annotate-dialog.tsx`).

use gpui_kit::{App, Window};

use super::capture::Attachment;

pub fn open(file: Attachment, done: impl Fn(Attachment, &mut Window, &mut App) + 'static, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    closed(window, cx);
    done(file, window, cx);
}
