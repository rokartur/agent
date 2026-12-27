//! Copies of files into Downloads (`file-download.tsx`): the original on disk, never what an editor holds.

use ade_host::file_preview::preview_save;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Render, Role, SharedString, Window, base, deferred, div, px, relative};

use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, raised, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::tooltip::tip;

pub struct Download {
    session: String,
    pub saving: bool,
    /// What it says after the last one, and whether that is an error.
    notice: Option<(bool, SharedString)>,
}

impl Download {
    pub fn new(session: String) -> Download {
        Download { session, saving: false, notice: None }
    }

    pub fn save(&mut self, path: String, cx: &mut Context<Download>) {
        if self.saving {
            return;
        }
        (self.saving, self.notice) = (true, None);
        cx.notify();
        let session = self.session.clone();
        let saving = host::call(move |app| async move { preview_save(app.state(), session, path).await }, cx);
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            let _ = this.update(cx, |view, cx| {
                view.saving = false;
                view.notice = Some(match saved {
                    Ok(file) => (false, tr_with("Saved {name} to Downloads.", &[("name", &file.rsplit(['/', '\\']).next().unwrap_or_default())], cx)),
                    Err(error) => (true, tr_with("Could not save this file. {error}", &[("error", &error)], cx)),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// The button of a toolbar.
    pub fn button(this: &Entity<Download>, path: String, cx: &App) -> AnyElement {
        let saving = this.read(cx).saving;
        let label = tr(if saving { "Preparing file…" } else { "Save file" }, cx);
        let (this, over) = (this.clone(), look(cx).surface_muted);
        let button = base::Button::new("save-file")
            .accessibility_label(label.clone())
            .disabled(saving)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(radius::CONTROL)
            .text_color(look(cx).text_secondary)
            .when(saving, |button| button.opacity(0.5))
            .when(!saving, |button| button.hover(move |style| style.bg(over)))
            .on_click(move |_, _, cx| this.update(cx, |download, cx| download.save(path.clone(), cx)))
            .child(icon("arrow-down", 14.));
        tip(button, label).into_any_element()
    }
}

/// The message over the lower right corner of the view that holds it.
impl Render for Download {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Download>) -> impl IntoElement {
        let Some((error, line)) = self.notice.clone() else { return div().into_any_element() };
        let look = look(cx);
        let color = if error { look.danger } else { look.foreground };
        let dismiss = Button::new("dismiss")
            .variant(Variant::Ghost)
            .size_of(Size::Sm)
            .name(tr("Dismiss download message", cx))
            .icon("close", 16.)
            .on_click(cx.listener(|this, _, _, cx| {
                this.notice = None;
                cx.notify();
            }));
        let message = text(div(), 400, 12., 16.)
            .id("download")
            .role(if error { Role::Alert } else { Role::Status })
            .aria_label(line.clone())
            .absolute()
            .right(px(8.))
            .bottom(px(8.))
            .flex()
            .max_w(px(352.))
            .items_start()
            .gap(px(4.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .bg(look.surface)
            .px(px(8.))
            .py(px(4.))
            .shadow(raised())
            .occlude()
            .child(div().flex_1().min_w_0().py(px(4.)).text_color(color).child(line))
            .child(dismiss);
        // It lies over the whole view and lets everything but itself through.
        div().absolute().inset_0().child(deferred(div().absolute().right_0().bottom_0().w(relative(0.9)).child(message))).into_any_element()
    }
}
