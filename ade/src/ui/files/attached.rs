//! A file added to a message, read in a dialog before it is sent (`ComposerFilePreviewDialog` of T3 Code).

use std::rc::Rc;
use std::sync::Arc;

use ade_host::file_preview::PreviewStat;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Task, Window, div, px};

use super::text::TextView;
use super::view::{Source, failure, waiting};
use crate::i18n::tr;
use crate::ui::kit::dialog::{Dialog, Header};

const MAX: usize = 16 << 20;

enum Shows {
    Reading,
    Text(Entity<TextView>),
    Nothing,
}

struct Attached {
    shows: Shows,
    _reading: Task<()>,
}

impl Attached {
    fn read(&mut self, name: String, bytes: Option<Arc<[u8]>>, window: &mut Window, cx: &mut Context<Attached>) {
        let text = bytes.as_deref().and_then(readable).map(str::to_string);
        self.shows = text.map_or(Shows::Nothing, |text| {
            let stat = PreviewStat { path: name, absolute: String::new(), directory: false, size: text.len() as u64, binary: false, modified_ms: None, executable: false };
            let source = Source { session: String::new(), stat: Rc::new(stat), open: Rc::new(|_, _, _| ()), focus: cx.focus_handle() };
            Shows::Text(cx.new(|cx| TextView::new(source, None, None, Some(text), window, cx)))
        });
        cx.notify();
    }
}

impl Render for Attached {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Attached>) -> impl IntoElement {
        let content = match &self.shows {
            Shows::Reading => waiting(tr("Loading…", cx), cx),
            Shows::Text(view) => view.clone().into_any_element(),
            Shows::Nothing => failure(tr("There is no preview of this file.", cx), cx),
        };
        div().size_full().min_h_0().child(content)
    }
}

/// The file as text, unless it is none.
fn readable(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok().filter(|text| bytes.len() <= MAX && !text.contains('\0'))?;
    Some(text.strip_prefix('\u{feff}').unwrap_or(text))
}

pub fn open(name: String, about: SharedString, read: impl FnOnce() -> Option<Arc<[u8]>> + Send + 'static, window: &mut Window, cx: &mut App) {
    let title = SharedString::from(name.clone());
    let read = cx.background_spawn(async move { read() });
    let view = cx.new(|cx| {
        let reading = cx.spawn_in(window, async move |this, cx| {
            let bytes = read.await;
            let _ = this.update_in(cx, |this: &mut Attached, window, cx| this.read(name, bytes, window, cx));
        });
        Attached { shows: Shows::Reading, _reading: reading }
    });
    Dialog::new(move |dialog, window, _| {
        let high = (window.viewport_size().height * 0.85).min(px(832.));
        div().flex().flex_col().h(high - px(2.)).child(Header::new(dialog).title(title.clone()).description(about.clone())).child(div().flex_1().min_h_0().child(view.clone()))
    })
    .w(px(896.))
    .fades()
    .open(window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_is_read() {
        assert_eq!(readable("\u{feff}Zażółć".as_bytes()), Some("Zażółć"));
        assert_eq!([readable(b"a\0b"), readable(b"\xff\xfe"), readable(&vec![b'a'; MAX + 1])], [None; 3]);
    }
}
