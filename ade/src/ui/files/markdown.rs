//! Rendered Markdown files and Jupyter notebooks (`MarkdownViewer`, `NotebookViewer`): links to files of the project open
//! here, pictures come from the disk and never from the web, and a comment may stand on any block.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use ade_host::file_preview::{PreviewStat, preview_stat};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, MouseMoveEvent, RenderImage, ScrollHandle, SharedString, Subscription, Task, WeakEntity, Window, div, img, px};

use super::comments::{self, Anchor};
use super::kind::{FULL_MAX, extension, mask_frontmatter};
use super::link::{self, Target, file_link};
use super::notebook::{self, CellKind, Notebook, Output};
use super::view::{Find, Found, Load, Preview, Source, frame, load, mark, read};
use super::{image, outside, review, rows};
use crate::i18n::tr;
use crate::look::{look, mono_family, radius, text};
use crate::ui::kit::markdown::{DrawPicture, Markdown, Places};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::selectable::selectable;

enum Content {
    Markdown {
        shown: SharedString,
        blocks: Rc<Vec<Anchor>>,
    },
    /// The pictures of the outputs in their order.
    Notebook(Rc<Notebook>, Vec<Option<Arc<RenderImage>>>),
}

#[derive(Clone)]
enum Picture {
    Wait,
    Failed,
    Ready(Arc<RenderImage>, f32),
}

pub struct DocumentView {
    file: Source,
    content: Load<Content>,
    find: Entity<Find>,
    /// The active match is not in view yet.
    reveal: Rc<Cell<bool>>,
    scroll: ScrollHandle,
    places: Places,
    /// The block a comment would be on: the last one under the pointer or stepped to.
    block: usize,
    pictures: HashMap<String, Picture>,
    _loading: Task<()>,
    _events: [Subscription; 2],
}

/// The bytes of a text file as a browser reads them.
pub fn decode(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned()
}

/// Whether a link may leave the app.
fn is_web(href: &str) -> bool {
    ["http:", "https:", "mailto:"].iter().any(|scheme| href.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)))
}

impl DocumentView {
    pub fn new(file: Source, window: &mut Window, cx: &mut Context<DocumentView>) -> DocumentView {
        let find = cx.new(|cx| Find::new("Find in preview", &file.focus, window, cx));
        let found = cx.subscribe(&find, |this: &mut DocumentView, _, _: &Found, cx| {
            this.reveal.set(true);
            cx.notify();
        });
        cx.on_release(|view, cx| view.forget(cx)).detach();
        let mut view = DocumentView {
            file,
            content: Load::new(cx),
            find,
            reveal: Rc::default(),
            scroll: ScrollHandle::new(),
            places: Places::default(),
            block: 0,
            pictures: HashMap::new(),
            _loading: Task::ready(()),
            _events: [found, comments::watch(cx)],
        };
        view.start(cx);
        view
    }

    fn forget(&mut self, cx: &mut App) {
        for picture in self.pictures.drain() {
            if let (_, Picture::Ready(image, _)) = picture {
                cx.drop_image(image, None);
            }
        }
        if let Load::Ready(Content::Notebook(_, images)) = &self.content {
            for image in images.iter().flatten() {
                cx.drop_image(image.clone(), None);
            }
        }
    }

    fn start(&mut self, cx: &mut Context<DocumentView>) {
        let (path, svg) = (self.file.path().to_string(), cx.svg_renderer());
        let make = move |bytes: Vec<u8>| {
            let source = decode(&bytes);
            if extension(&path) != "ipynb" {
                return Ok((Some((SharedString::from(mask_frontmatter(&source)), comments::of_markdown(&path, &source))), None));
            }
            let notebook = notebook::parse(&source)?;
            let outputs = notebook.cells.iter().flat_map(|cell| &cell.outputs);
            let images = outputs.map(|output| match output {
                Output::Image(mime, bytes) => image::decode(&format!("output.{}", if *mime == "image/svg+xml" { "svg" } else { &mime[6..] }), bytes.clone(), svg.clone()).ok(),
                _ => None,
            });
            let images = images.collect();
            Ok((None, Some((notebook, images))))
        };
        let place = |view: &mut DocumentView, read: Load<(Option<(SharedString, Vec<Anchor>)>, Option<(Notebook, Vec<Option<Arc<RenderImage>>>)>)>, cx: &mut Context<DocumentView>| {
            view.forget(cx);
            view.content = match read {
                Load::Wait(line) => Load::Wait(line),
                Load::Failed(error) => Load::Failed(error),
                Load::Ready((Some((shown, blocks)), _)) => Load::Ready(Content::Markdown { shown, blocks: Rc::new(blocks) }),
                Load::Ready((None, Some((notebook, images)))) => Load::Ready(Content::Notebook(Rc::new(notebook), images)),
                Load::Ready((None, None)) => return,
            };
        };
        self._loading = load(&self.file, FULL_MAX, make, place, cx);
    }

    fn follow(&mut self, href: &str, window: &mut Window, cx: &mut Context<DocumentView>) {
        if href.starts_with('#') {
            let found = self.places.borrow().find(href);
            if let Some(block) = found {
                self.show(block, false, cx);
            }
            return;
        }
        match file_link(&self.file.folder(), href, self.file.path()) {
            Some(Target::Inside(file)) => (self.file.open)(file, window, cx),
            Some(Target::Outside(target)) => outside::open(target, window, cx),
            None if is_web(href) => cx.open_url(href),
            None => {}
        }
    }

    /// Scrolls to a block: into the middle of the view, or to its top.
    fn show(&mut self, block: usize, middle: bool, cx: &mut Context<DocumentView>) {
        let Some(place) = self.places.borrow().boxes.get(block).copied() else { return };
        let (view, mut offset) = (self.scroll.bounds(), self.scroll.offset());
        let by = if middle { place.center().y - view.center().y } else { place.top() - view.top() };
        offset.y = (offset.y - by).clamp(-self.scroll.max_offset().y, px(0.));
        self.scroll.set_offset(offset);
        cx.notify();
    }

    /// The picture at `src`, whose reading begins when it is first drawn; None when it is no file of the project.
    fn picture(&mut self, src: &str, cx: &mut Context<DocumentView>) -> Option<Picture> {
        let path = link::resolve(self.file.path(), src)?.path;
        if let Some(picture) = self.pictures.get(&path) {
            return Some(picture.clone());
        }
        self.pictures.insert(path.clone(), Picture::Wait);
        let (session, svg) = (self.file.session.clone(), cx.svg_renderer());
        cx.spawn(async move |this, cx| {
            let read = async {
                let (id, file) = (session.clone(), path.clone());
                let stat = cx.update(|cx| crate::host::call(move |app| async move { preview_stat(app.state(), id, file).await }, cx)).await?;
                if stat.directory || stat.size > FULL_MAX {
                    return Err("too large".to_string());
                }
                let bytes = read(&session, &stat.path, stat.size, |_, _| (), cx).await?;
                let name = path.clone();
                cx.background_spawn(async move { image::decode(&name, bytes, svg) }).await
            };
            let picture = read.await.map_or(Picture::Failed, |image| Picture::Ready(image, image::density(&path)));
            let _ = this.update(cx, |view, cx| {
                view.pictures.insert(path, picture);
                cx.notify();
            });
        })
        .detach();
        Some(Picture::Wait)
    }

    fn pictures(&self, cx: &Context<DocumentView>) -> DrawPicture {
        let view = cx.weak_entity();
        Rc::new(move |src, alt, _, cx| draw_picture(&view, src, alt, cx))
    }

    fn markdown(&self, id: impl Into<gpui_kit::ElementId>, source: SharedString, cx: &Context<DocumentView>) -> Markdown {
        let view = cx.weak_entity();
        Markdown::new(id, source).base().on_link(move |target, _, window, cx| {
            let _ = view.update(cx, |view, cx| view.follow(&target.href, window, cx));
        })
    }

    fn notebook(&self, notebook: &Notebook, images: &[Option<Arc<RenderImage>>], cx: &Context<DocumentView>) -> AnyElement {
        let look = look(cx);
        let mono = mono_family(cx);
        let mut images = images.iter();
        let cells: Vec<AnyElement> = notebook
            .cells
            .iter()
            .enumerate()
            .map(|(index, cell)| {
                if cell.kind == CellKind::Markdown {
                    let secondary = look.text_secondary;
                    let named: DrawPicture = Rc::new(move |_, alt, _, _| div().text_color(secondary).child(format!("[{alt}]")).into_any_element());
                    images.by_ref().take(cell.outputs.len()).for_each(drop);
                    return self.markdown(("cell", index), cell.source.clone().into(), cx).pictures(named).into_any_element();
                }
                let count = if cell.kind == CellKind::Code { format!("[{}]", cell.count.map_or(" ".to_string(), |count| count.to_string())) } else { String::new() };
                let code = |line: String| text(div(), 400, 12., 16.).font_family(mono.clone()).child(rows::words(line, "\n\n").said());
                let source = ScrollArea::plain("source", ScrollbarAxis::Horizontal)
                    .wide()
                    .flex_1()
                    .rounded(radius::MD)
                    .border_1()
                    .border_color(look.border_subtle)
                    .bg(look.surface_muted)
                    .child(code(cell.source.clone()).p(px(8.)).whitespace_nowrap());
                let outputs: Vec<AnyElement> = cell
                    .outputs
                    .iter()
                    .enumerate()
                    .map(|(at, output)| {
                        let image = images.next().cloned().flatten();
                        let content = match (output, image) {
                            (Output::Image(kind, _), Some(image)) => {
                                let scale = if *kind == "image/svg+xml" { image::density("a.svg") } else { 1. };
                                sized(&image, scale, format!("Output {} of cell {}", at + 1, index + 1))
                            }
                            (Output::Image(..), None) => div().child(format!("Output {} of cell {}", at + 1, index + 1)).into_any_element(),
                            (Output::Error(line), _) => code(line.clone()).text_color(look.danger).into_any_element(),
                            (Output::Text(line), _) => code(line.clone()).into_any_element(),
                        };
                        div().id(("output", at)).ml(px(56.)).min_w_0().child(content).into_any_element()
                    })
                    .collect();
                div()
                    .id(("cell", index))
                    .role(gpui_kit::Role::Region)
                    .aria_label(format!("Cell {}", index + 1))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(text(div(), 400, 12., 16.).flex_none().w(px(48.)).pt(px(8.)).text_right().font_family(mono.clone()).text_color(look.text_muted).child(count))
                            .child(source),
                    )
                    .children(outputs)
                    .into_any_element()
            })
            .collect();
        div().flex().flex_col().gap(px(12.)).children(cells).into_any_element()
    }
}

/// A picture called `name`, as wide as it is or as there is room. The box around it has the role: the engine gives none
/// to a picture itself.
fn sized(image: &Arc<RenderImage>, scale: f32, name: String) -> AnyElement {
    let natural = image.size(0);
    let picture = img(image.clone()).w_full();
    div().id("image").role(gpui_kit::Role::Image).aria_label(name).w(px(natural.width.0 as f32 / scale)).max_w_full().child(picture).into_any_element()
}

/// A picture of the project as it is on disk; one on the web is only a link, and one that cannot be read its text.
fn draw_picture(view: &WeakEntity<DocumentView>, src: &str, alt: &str, cx: &mut App) -> AnyElement {
    let secondary = look(cx).text_secondary;
    match view.update(cx, |view, cx| view.picture(src, cx)).ok().flatten() {
        Some(Picture::Ready(image, scale)) => sized(&image, scale, alt.to_string()),
        Some(Picture::Wait) => div().text_color(secondary).child(alt.to_string()).into_any_element(),
        Some(Picture::Failed) | None => {
            let name = if alt.is_empty() { src } else { alt }.to_string();
            if !is_web(src) || src.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("mailto:")) {
                return div().text_color(secondary).child(format!("[{name}]")).into_any_element();
            }
            let href = src.to_string();
            div()
                .id("image-link")
                .role(gpui_kit::Role::Link)
                .aria_label(name.clone())
                .tab_index(0)
                .cursor_pointer()
                .text_color(look(cx).accent)
                .hover(|style| style.underline())
                .child(name)
                .on_click(move |_, _, cx| cx.open_url(&href))
                .into_any_element()
        }
    }
}

impl Preview for DocumentView {
    fn reload(&mut self, stat: Rc<PreviewStat>, _: &mut Window, cx: &mut Context<DocumentView>) {
        self.file.stat = stat;
        self.start(cx);
    }
}

impl Render for DocumentView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<DocumentView>) -> impl IntoElement {
        let (name, content, blocks) = match self.content.show(cx) {
            Err(note) => return div().flex().flex_col().size_full().track_focus(&self.file.focus).key_context("Preview").child(note).into_any_element(),
            Ok(Content::Markdown { shown, blocks }) => {
                let document = self.markdown("document", shown.clone(), cx).anchors().pictures(self.pictures(cx)).places(&self.places);
                ("markdown", document.into_any_element(), Some(blocks.clone()))
            }
            Ok(Content::Notebook(notebook, images)) => ("notebook", self.notebook(notebook, images, cx), None),
        };
        let (find, scroll, reveal) = (self.find.clone(), self.scroll.clone(), self.reveal.clone());
        let marked = selectable("texts", content).over(move |texts, window, cx| mark(&find, texts, &scroll, &reveal, window, cx));
        let area = ScrollArea::plain("body", ScrollbarAxis::Vertical)
            .name(self.file.path().to_string())
            .focusable()
            .track_scroll(&self.scroll)
            .track_focus(&self.file.focus)
            .flex_1()
            .child(div().w_full().max_w(px(896.)).mx_auto().px(px(24.)).py(px(20.)).child(marked));
        let bar = blocks.filter(|blocks| !blocks.is_empty()).map(|blocks| {
            let current = self.block.min(blocks.len() - 1);
            let at = blocks[current].clone();
            let view = cx.weak_entity();
            let steps = review::blocks(
                &at,
                current,
                blocks.len(),
                move |to, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.block = to;
                        view.show(to, true, cx);
                    });
                },
                cx,
            );
            review::bar(&self.file.session, self.file.path(), "Comment on this block", Some(steps), move |_| Some(at.clone()), cx)
        });
        frame(name, &self.find, true, cx)
            .size_full()
            .child(
                div()
                    .id("blocks")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        let under = this.places.borrow().boxes.iter().position(|place| place.contains(&event.position));
                        if let Some(block) = under.filter(|block| *block != this.block && this.scroll.bounds().contains(&event.position)) {
                            this.block = block;
                            cx.notify();
                        }
                    }))
                    .child(area),
            )
            .children(bar)
            .into_any_element()
    }
}
