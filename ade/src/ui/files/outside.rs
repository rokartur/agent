//! A file outside the workspace that a link names (`outside-file.tsx`). The link opens nothing by itself: the person picks
//! the file, and its text lives only in this dialog, never in the workspace, a draft or a history.

use std::path::Path;
use std::rc::Rc;

use ade_host::file_preview::PreviewStat;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, PathPromptOptions, Role, SharedString, Task, Window, div, px, relative};
use icu_normalizer::ComposingNormalizerBorrowed;

use super::link::OutsideFile;
use super::text::TextView;
use super::view::Source;
use crate::host;
use crate::i18n::tr;
use crate::look::{look, text};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};

const MAX: u64 = 16 << 20;

struct Outside {
    target: OutsideFile,
    dialog: Option<Handle>,
    reading: bool,
    error: Option<&'static str>,
    text: Option<Entity<TextView>>,
    _choosing: Task<()>,
}

/// The text of the file the person chose for `name`.
fn choose(path: &Path, name: &str) -> Result<String, &'static str> {
    const UNREADABLE: &str = "Could not read this file. Choose a UTF-8 text file and try again.";
    let nfc = ComposingNormalizerBorrowed::new_nfc();
    if path.file_name().is_none_or(|chosen| nfc.normalize(&chosen.to_string_lossy()) != nfc.normalize(name)) {
        return Err("That file has a different name. Choose the file named above.");
    }
    if std::fs::metadata(path).map_err(|_| UNREADABLE)?.len() > MAX {
        return Err("This file is larger than 16 MiB. Choose a smaller text file.");
    }
    let text = String::from_utf8(std::fs::read(path).map_err(|_| UNREADABLE)?).map_err(|_| UNREADABLE)?;
    let text = text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text);
    if text.contains('\0') { Err("Choose a UTF-8 text file.") } else { Ok(text) }
}

impl Outside {
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Outside>) {
        let chosen = host::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None }, cx);
        let name = self.target.name.clone();
        self._choosing = cx.spawn_in(window, async move |this, cx| {
            let Ok(paths) = chosen.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                (this.reading, this.error) = (true, None);
                cx.notify();
            });
            let read = cx.background_spawn(async move { choose(&path, &name) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.reading = false;
                match read {
                    Ok(text) => this.show(text, window, cx),
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        });
    }

    fn show(&mut self, text: String, window: &mut Window, cx: &mut Context<Outside>) {
        let stat = PreviewStat { path: self.target.name.clone(), absolute: String::new(), directory: false, size: text.len() as u64, binary: false, modified_ms: None, executable: false };
        let source = Source { session: String::new(), stat: Rc::new(stat), open: Rc::new(|_, _, _| ()), focus: cx.focus_handle() };
        let (focus, line) = (source.focus.clone(), self.target.line);
        self.text = Some(cx.new(|cx| TextView::new(source, None, line, Some(text), window, cx)));
        focus.focus(window, cx);
    }
}

impl Render for Outside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Outside>) -> impl IntoElement {
        let look = look(cx);
        let line = |line: SharedString| text(div(), 400, 14., 20.).child(line);
        let note = line(tr("Read-only · Outside the workspace", cx)).text_color(look.text_secondary);
        let column = div().flex().flex_col().gap(px(12.)).child(note);
        if let Some(text) = &self.text {
            // The header and its line take 61 px, the padding of the body 32.
            return column.h((window.viewport_size().height * 0.84).max(px(200.)) - px(95.)).child(div().flex().flex_col().flex_1().min_h_0().child(text.clone()));
        }
        let danger = look.danger;
        column
            .child(line(tr("Choose the file on this computer to preview it. It won't be added to your project.", cx)))
            .children(self.error.map(|error| {
                let error = tr(error, cx);
                line(error.clone()).id("problem").role(Role::Alert).aria_label(error).text_color(danger)
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(cx.listener(|this, _, window, cx| {
                        if let Some(dialog) = this.dialog.clone() {
                            window.defer(cx, move |window, cx| dialog.close(window, cx));
                        }
                    })))
                    .child(
                        Button::new("choose")
                            .disabled(self.reading)
                            .label(tr(if self.reading { "Reading…" } else { "Choose file" }, cx))
                            .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
                    ),
            )
    }
}

/// Asks for the file `target` names and shows it.
pub fn open(target: OutsideFile, window: &mut Window, cx: &mut App) {
    let title = SharedString::from(target.name.clone());
    let view = cx.new(|_| Outside { target, dialog: None, reading: false, error: None, text: None, _choosing: Task::ready(()) });
    let (shown, name) = (view.clone(), title.clone());
    let dialog = Dialog::new(move |dialog, window, cx| {
        let wide = shown.read(cx).text.is_some();
        // The panel is as wide as its content once the file shows.
        div().when(wide, |content| content.w((window.viewport_size().width * 0.9).min(px(1024.)) - px(2.))).child(Header::new(dialog).title(title.clone())).child(body().child(shown.clone()))
    })
    .name(name)
    .w_auto()
    .min_w(px(448.))
    .max_w(relative(0.9))
    .open(window, cx);
    view.update(cx, |view, _| view.dialog = Some(dialog));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_text_file_shows() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        assert_eq!(choose(&file("a.txt", "\u{feff}Zażółć".as_bytes()), "a.txt").as_deref(), Ok("Zażółć"));
        assert_eq!(choose(&file("b.txt", b"b"), "a.txt"), Err("That file has a different name. Choose the file named above."));
        assert_eq!(choose(&file("c.txt", b"a\0b"), "c.txt"), Err("Choose a UTF-8 text file."));
        assert_eq!(choose(&file("d.txt", b"\xff\xfe"), "d.txt"), Err("Could not read this file. Choose a UTF-8 text file and try again."));
        let large = std::fs::File::create(folder.path().join("e.txt")).unwrap();
        large.set_len(MAX + 1).unwrap();
        assert_eq!(choose(&folder.path().join("e.txt"), "e.txt"), Err("This file is larger than 16 MiB. Choose a smaller text file."));
    }
}
