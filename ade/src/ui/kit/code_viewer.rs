//! `@rokartur/ui/code-viewer`: a block of code or a patch, colored, with its language, "Wrap lines", "Download" and
//! "Copy code"; one of more than 16 lines opens at that height. An answer's blocks have T3 Code's frame instead of the
//! kit's card.

use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, ElementId, Entity, FontWeight, Pixels, ScrollHandle, SharedString, Task, Window, div, linear_color_stop, linear_gradient, px, rgb, transparent_black,
};

use super::button::{Button, Size, Variant};
use super::code_lines::{Metrics, RowLook, Rows, Sign, SignAt, code_lines};
use super::sideways;
use super::typeset::spaced;
use crate::highlight::{self, Highlighted};
use crate::look::elements::{self, Hook};
use crate::look::page::length;
use crate::look::{fade, look, page, radius, text};
use crate::ui::icons::icon;

/// So many lines show before "Show all".
const COLLAPSE_AFTER: usize = 16;
const COLLAPSED: Pixels = px(384.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Code,
    Add,
    Remove,
    Hunk,
}

struct Text {
    code: SharedString,
    lines: Vec<Range<usize>>,
    /// A patch's kinds and its old and new numbers; empty for code.
    patch: Vec<Numbered>,
    colors: Entity<Highlighted>,
    first: usize,
    marked: HashSet<usize>,
    /// Of a line's number, and where the gutter starts and ends.
    digits: Pixels,
    start: Pixels,
    gutter: Pixels,
}

impl Rows for Text {
    fn count(&self) -> usize {
        self.lines.len()
    }

    fn text(&self, row: usize, _: usize) -> Option<&str> {
        self.lines.get(row).map(|line| &self.code[line.clone()])
    }

    fn look(&self, row: usize, _: usize, _: &Window, cx: &App) -> RowLook {
        let look = look(cx);
        let (kind, before, after) = self.patch.get(row).copied().unwrap_or((Line::Code, None, None));
        let marked = self.marked.contains(&(self.first + row));
        let (back, mark) = match kind {
            Line::Add => (Some(fade(look.success, 0.1)), Some(("+", look.success))),
            Line::Remove => (Some(fade(look.danger, 0.1)), Some(("−", look.danger))),
            Line::Hunk => (Some(look.surface_muted), None),
            Line::Code => (marked.then_some(look.surface_muted), None),
        };
        let mut gutter = Vec::new();
        if self.gutter > px(0.) {
            let mut number = |number: Option<usize>, right| gutter.extend(number.map(|number| Sign { text: number.to_string().into(), at: SignAt::Right(right), color: fade(look.text_muted, 0.6) }));
            let first = self.start + self.digits.max(px(24.));
            if self.patch.is_empty() {
                number(Some(self.first + row), first);
            } else {
                number(before, first);
                number(after, first + (self.digits + px(8.)).max(px(32.)));
            }
            let at = self.gutter - if self.patch.is_empty() { px(12.) } else { px(20.) };
            gutter.extend(mark.map(|(mark, color)| Sign { text: mark.into(), at: SignAt::Left(at), color }));
        }
        let line = self.colors.read(cx).line(row).filter(|_| kind != Line::Hunk);
        RowLook {
            back,
            color: if kind == Line::Hunk { look.text_muted } else { line.map_or(look.foreground, |_| highlight::plain(look.dark)) },
            colors: line.map(|line| highlight::colors(line, look.dark).collect()).unwrap_or_default(),
            gutter,
            ..Default::default()
        }
    }
}

/// A patch's line with its number in the old and in the new file.
type Numbered = (Line, Option<usize>, Option<usize>);

/// A patch's text without its signs, what each line is, and the new version alone.
fn read_patch(patch: &str) -> (String, Vec<Numbered>, String) {
    let (mut text, mut after) = (Vec::new(), Vec::new());
    let mut lines = Vec::new();
    let (mut old, mut new) = (1, 1);
    for line in patch.split('\n') {
        if line.starts_with("@@") {
            if let Some((from, to)) = hunk_start(line) {
                (old, new) = (from, to);
            }
            lines.push((Line::Hunk, None, None));
            text.push(line);
            continue;
        }
        let own = line.strip_prefix(['+', '-', ' ']).unwrap_or(line);
        let next = |number: &mut usize| {
            *number += 1;
            Some(*number - 1)
        };
        if line.starts_with('-') {
            lines.push((Line::Remove, next(&mut old), None));
        } else {
            let added = line.starts_with('+');
            lines.push(if added { (Line::Add, None, next(&mut new)) } else { (Line::Code, next(&mut old), next(&mut new)) });
            after.push(own);
        }
        text.push(own);
    }
    (text.join("\n"), lines, after.join("\n"))
}

/// The first old and new line of `@@ -1,3 +1,4 @@`.
fn hunk_start(line: &str) -> Option<(usize, usize)> {
    let (ranges, _) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let start = |range: &str| range.split(',').next()?.parse().ok();
    Some((start(old)?, start(new)?))
}

/// What a block keeps while it is shown.
struct State {
    source: Option<Source>,
    text: Option<Rc<Text>>,
    /// What "Copy code" takes: a patch's new version.
    copy: SharedString,
    wrap: bool,
    expanded: bool,
    copied: Option<Task<()>>,
    scroll: ScrollHandle,
}

#[derive(Clone, PartialEq)]
struct Source {
    code: SharedString,
    language: SharedString,
    patch: bool,
    growing: bool,
    first: Option<usize>,
    numbers: bool,
    marked: Vec<usize>,
    advance: Pixels,
    start: Pixels,
}

impl State {
    fn follow(&mut self, source: Source, cx: &mut Context<Self>) {
        if self.source.as_ref() == Some(&source) {
            return;
        }
        let (code, patch, after) = if source.patch {
            let (code, patch, after) = read_patch(&source.code);
            (code.into(), patch, after.into())
        } else {
            (source.code.clone(), Vec::new(), source.code.clone())
        };
        let same = self.source.as_ref().is_some_and(|kept| kept.language == source.language);
        let colors = match self.text.take().filter(|_| same) {
            Some(text) => {
                text.colors.update(cx, |colors, cx| colors.set(code.clone(), source.growing, cx));
                text.colors.clone()
            }
            None => {
                let colors = cx.new(|cx| Highlighted::new(source.language.clone(), code.clone(), source.growing, cx));
                cx.observe(&colors, |_, _, cx| cx.notify()).detach();
                colors
            }
        };
        let mut start = 0;
        let lines: Vec<_> = code
            .split('\n')
            .map(|line| {
                let own = start..start + line.len();
                start = own.end + 1;
                own
            })
            .collect();
        let first = source.first.unwrap_or(1);
        let widest = patch.iter().filter_map(|(_, old, new)| (*old).max(*new)).max().unwrap_or(if source.patch { 1 } else { first + lines.len() - 1 });
        let digits = source.advance * widest.to_string().len() as f32;
        let gutter = match (source.patch, source.numbers) {
            (true, _) => source.start + digits.max(px(24.)) + (digits + px(8.)).max(px(32.)) + px(28.),
            (false, true) => source.start + digits.max(px(24.)) + px(16.),
            (false, false) => px(0.),
        };
        self.copy = after;
        self.text = Some(Rc::new(Text { code, lines, patch, colors, first, marked: source.marked.iter().copied().collect(), digits, start: source.start, gutter }));
        self.source = Some(source);
    }
}

/// `ui-monospace` and what follows it on the web, where the transcript names it instead of the window's own.
pub fn transcript_mono() -> gpui_kit::Font {
    gpui_kit::font(if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(windows) {
        "Consolas"
    } else {
        "Liberation Mono"
    })
}

#[derive(IntoElement)]
pub struct CodeViewer {
    id: ElementId,
    code: SharedString,
    language: SharedString,
    patch: bool,
    growing: bool,
    filename: Option<SharedString>,
    first: Option<usize>,
    numbers: bool,
    marked: Vec<usize>,
    wrap: bool,
    transcript: bool,
}

impl CodeViewer {
    pub fn new(id: impl Into<ElementId>, code: impl Into<SharedString>) -> CodeViewer {
        CodeViewer {
            id: id.into(),
            code: code.into(),
            language: SharedString::default(),
            patch: false,
            growing: false,
            filename: None,
            first: None,
            numbers: false,
            marked: Vec::new(),
            wrap: false,
            transcript: false,
        }
    }

    /// A Markdown fence, with what its first line says: `title=` or `filename=`, `{1,3-5}`, `startLine=10` and
    /// `showLineNumbers`.
    pub fn fence(id: impl Into<ElementId>, language: &str, meta: &str, code: impl Into<SharedString>, open: bool) -> CodeViewer {
        let mut viewer = CodeViewer::new(id, code);
        let after = |name: &str| meta.split_once(name).map(|(_, rest)| rest);
        let title = after("title=").or_else(|| after("filename=")).and_then(|rest| match rest.chars().next()? {
            quote @ ('"' | '\'') => rest[1..].split_once(quote).map(|(name, _)| name),
            _ => rest.split_whitespace().next(),
        });
        viewer.filename = title.filter(|title| !title.is_empty()).map(|title| title.to_owned().into());
        viewer.first = after("startLine=").and_then(|rest| rest[..rest.len() - rest.trim_start_matches(|char: char| char.is_ascii_digit()).len()].parse().ok());
        viewer.numbers = viewer.first.is_some() || meta.split(|char: char| !char.is_alphanumeric()).any(|word| word == "showLineNumbers" || word == "lineNumbers");
        for part in after("{").and_then(|rest| rest.split_once('}')).map_or("", |(ranges, _)| ranges).split(',') {
            let (from, to) = part.split_once('-').unwrap_or((part, part));
            if let (Ok(from), Ok(to)) = (from.trim().parse::<usize>(), to.trim().parse::<usize>()) {
                viewer.marked.extend((from..=to).take(1000));
            }
        }
        viewer.patch = language == "diff";
        viewer.growing = open;
        viewer.language = match (&viewer.filename, viewer.patch) {
            (Some(name), true) => name.rsplit_once('.').map_or("text".into(), |(_, extension)| extension.to_lowercase().into()),
            (None, true) => "text".into(),
            _ => language.to_owned().into(),
        };
        viewer
    }

    pub fn wrap(mut self, wrap: bool) -> CodeViewer {
        self.wrap = wrap;
        self
    }

    /// The frame of an answer's code: the language and two small buttons on one surface with the code.
    pub fn transcript(mut self) -> CodeViewer {
        self.transcript = true;
        self
    }
}

impl RenderOnce for CodeViewer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| State {
            source: None,
            text: None,
            copy: SharedString::default(),
            wrap: self.wrap,
            expanded: false,
            copied: None,
            scroll: ScrollHandle::new(),
        });
        let mono = if self.transcript { transcript_mono() } else { look(cx).mono.clone() };
        // An answer's code takes the font a person chose, its names do not.
        let font = if look(cx).choice.mono.is_empty() { mono.clone() } else { look(cx).mono.clone() };
        let chosen = look(cx).choice.code_size;
        let (muted, dark) = (look(cx).text_muted, look(cx).dark);
        let (size, line, pad, edge) = if self.transcript { (page::px(13.), page::px(17.875), px(12.8), px(14.4)) } else { (px(14.), px(24.), px(12.), px(16.)) };
        let (size, line) = match () {
            () if chosen == 13. && look(cx).choice.mono.is_empty() => (size, line),
            () => {
                let chosen = px(look(cx).choice.fixed(chosen));
                (chosen, if self.transcript { chosen * 1.375 } else { line })
            }
        };
        let own = if self.transcript { elements::words(Hook::Code, cx) } else { Default::default() };
        let size = own.font_size.map_or(size, |size| size.to_pixels(px(16.)));
        let line = own.line_height.map_or(line, |line| line.to_pixels(size.into(), px(16.)));
        let font = own.font_family.map_or(font.clone(), |family| gpui_kit::Font { family, fallbacks: own.font_fallbacks, ..font });
        let system = window.text_system();
        let advance = system.advance(system.resolve_font(&font), size, '0').map_or(px(8.), |advance| advance.width);
        let start = px(16.) + if self.transcript { edge } else { px(0.) };
        let source =
            Source { code: self.code, language: self.language.clone(), patch: self.patch, growing: self.growing, first: self.first, numbers: self.numbers, marked: self.marked, advance, start };
        let ended = state.read(cx).source.as_ref().is_some_and(|kept| kept.growing) && !self.growing;
        state.update(cx, |state, cx| state.follow(source, cx));
        let State { text: code, wrap, expanded, scroll, .. } = state.read(cx);
        let (code, wrap, expanded, scroll) = (code.clone().expect("it follows a source"), *wrap, *expanded, scroll.clone());
        let area = sideways::reached(sideways::keeps(div().id("code"), &scroll), &scroll, window, cx);
        let look = look(cx);
        let count = code.count();
        let collapsible = count > COLLAPSE_AFTER;
        let collapsed = collapsible && !expanded;
        // A block that still comes follows its last line; once whole it goes back to its first.
        if ended && collapsed {
            scroll.set_offset(Default::default());
        } else if self.growing && scroll.max_offset().y + scroll.offset().y < px(32.) {
            scroll.scroll_to_bottom();
        }
        let (label, mark) = language(&self.language);
        let label = self.filename.clone().unwrap_or(label);
        let back = if !self.transcript { look.surface } else { rgb(if dark { 0x090909 } else { 0xfafafa }).into() };
        let metrics = Metrics {
            font,
            size,
            line,
            wrap,
            sides: 1,
            gutter: code.gutter,
            before: if code.gutter > px(0.) { px(0.) } else { edge },
            after: if self.transcript { edge } else { px(16.) },
            pad: (pad, pad),
            back,
            rule: transparent_black(),
        };
        let caret = self.growing.then(|| fade(look.foreground, 0.6));
        let shade = |from: f32, to: f32| linear_gradient(0., linear_color_stop(fade(back, from), 0.), linear_color_stop(fade(back, to), 1.));
        let region = div()
            .relative()
            .child(
                area.data("tag", "pre")
                    .role(gpui_kit::Role::Region)
                    .aria_label(format!("{label} code"))
                    // As a row's own item the text is as wide as its longest line, which is what there is to scroll.
                    .flex()
                    .items_start()
                    .overflow_scroll()
                    .when(collapsed, |region| region.max_h(COLLAPSED))
                    .child(div().id("text").data("tag", "span").flex().flex_none().min_w_full().when(wrap, |row| row.w_full()).child(code_lines("lines", code.clone(), metrics).caret(caret))),
            )
            // The web fades the text out; over one flat surface that surface fading in is the same.
            .when(collapsed, |region| {
                region.child(div().absolute().left_0().right_0().bottom_0().h(px(48.)).bg(shade(1., 0.8))).child(div().absolute().left_0().right_0().bottom(px(48.)).h(px(48.)).bg(shade(0.8, 0.)))
            });
        let icon_size = if self.transcript { px(14.) } else { px(16.) };
        let header_mark = div().flex_none().text_color(muted).child(language_mark(mark, icon_size, cx));
        let buttons = Buttons { state: state.clone(), small: self.transcript, off: self.growing };
        let header = if self.transcript {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .pt(px(6.))
                .pr(px(6.))
                .pl(px(12.))
                .text_color(fade(look.foreground, 0.72))
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(6.))
                        .child(header_mark)
                        .children(self.filename.map(|name| text(div(), 500, 11., 15.125).font_family(mono.family.clone()).min_w_0().truncate().child(name))),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(2.))
                        .id("actions")
                        .role(gpui_kit::Role::Toolbar)
                        .aria_label("Code block actions")
                        .child(buttons.wrap(wrap, cx))
                        .child(buttons.copy(cx)),
                )
        } else {
            let added = code.patch.iter().filter(|(kind, ..)| *kind == Line::Add).count();
            let removed = code.patch.iter().filter(|(kind, ..)| *kind == Line::Remove).count();
            let name = label.clone();
            div()
                .flex()
                .min_h(px(44.))
                .min_w_0()
                .items_center()
                .gap(px(2.))
                .border_b_1()
                .border_color(look.border_subtle)
                .bg(look.surface_raised)
                .py(px(6.))
                .pl(px(12.))
                .pr(px(6.))
                .child(header_mark)
                .child(text(div(), 500, 14., 20.).ml(px(4.)).min_w_0().flex_1().truncate().text_color(look.text_secondary).child(name))
                .when(self.patch, |header| {
                    header.child(
                        text(div(), 400, 12., 16.)
                            .font_family(look.mono.family.clone())
                            .flex()
                            .flex_none()
                            .gap(px(7.2))
                            .mr(px(4.))
                            .child(div().text_color(look.success).child(format!("+{added}")))
                            .child(div().text_color(look.danger).child(format!("−{removed}"))),
                    )
                })
                .child(buttons.wrap(wrap, cx))
                .child(buttons.download(self.filename.clone(), &self.language))
                .child(buttons.copy(cx))
        };
        let toggle = state.clone();
        let expand = (collapsible && !self.growing).then(|| {
            let label = if expanded { "Show less".to_string() } else { format!("Show all {count} lines") };
            div().border_t_1().border_color(look.border_subtle).bg(look.surface_raised).p(px(4.)).child(
                Button::new("expand").variant(Variant::Ghost).size_of(Size::Sm).w_full().label(label).icon(if expanded { "chevron-up" } else { "chevron-down" }, length(16.)).on_click(
                    move |_, _, cx| {
                        toggle.update(cx, |state, cx| {
                            state.expanded = !state.expanded;
                            state.scroll.set_offset(Default::default());
                            cx.notify();
                        });
                    },
                ),
            )
        });
        let border = if self.transcript { if dark { transparent_black() } else { rgb(0xebebed).into() } } else { look.border };
        let block = text(div(), 400, 14., 20.)
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden()
            .rounded(if self.transcript { radius::LG } else { radius::PANEL })
            .border_1()
            .border_color(border)
            .bg(back)
            .child(header)
            .child(region)
            .children(expand);
        if self.transcript { elements::hook(block, Hook::Code, cx) } else { block }
    }
}

struct Buttons {
    state: Entity<State>,
    small: bool,
    off: bool,
}

impl Buttons {
    fn button(&self, id: &'static str) -> Button {
        let button = Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).px_0();
        if self.small { button.size(px(24.)).min_h(px(24.)).rounded(px(6.)) } else { button.size(px(28.)) }
    }

    fn glyph(&self) -> f32 {
        if self.small { 12. } else { 16. }
    }

    fn wrap(&self, on: bool, cx: &App) -> Button {
        let (state, look) = (self.state.clone(), look(cx));
        let button = self.button("wrap").name("Wrap lines").lit(on).tooltip(if on { "Don’t wrap lines" } else { "Wrap lines" }).icon("wrap-text", self.glyph());
        button.when(on, |button| button.text_color(look.foreground)).on_click(move |_, _, cx| {
            state.update(cx, |state, cx| {
                state.wrap = !state.wrap;
                cx.notify();
            });
        })
    }

    fn copy(&self, cx: &App) -> Button {
        let state = self.state.clone();
        let copied = state.read(cx).copied.is_some();
        let glyph = icon(if copied { "check" } else { "copy" }, self.glyph()).when(copied, |icon| icon.text_color(look(cx).success));
        self.button("copy").name("Copy code").tooltip("Copy code").disabled(self.off).child(glyph).on_click(move |_, _, cx| {
            let code = state.read(cx).copy.to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(code));
            state.update(cx, |state, cx| {
                state.copied = Some(cx.spawn(async move |state, cx| {
                    cx.background_executor().timer(Duration::from_millis(1900)).await;
                    let _ = state.update(cx, |state: &mut State, cx| {
                        state.copied = None;
                        cx.notify();
                    });
                }));
                cx.notify();
            });
        })
    }

    fn download(&self, filename: Option<SharedString>, language: &str) -> Button {
        let state = self.state.clone();
        let name = filename.map_or_else(|| format!("snippet.{}", extension(language)), |name| name.rsplit('/').next().unwrap_or_default().to_owned());
        let label = format!("Download {name}");
        self.button("download").name(label.clone()).tooltip(label).disabled(self.off).icon("download", self.glyph()).on_click(move |_, _, cx| {
            let code = state.read(cx).copy.to_string();
            let folder = dirs::download_dir().unwrap_or_else(|| PathBuf::from("/"));
            let chosen = cx.prompt_for_new_path(&folder, Some(&name));
            cx.spawn(async move |cx| {
                if let Ok(Ok(Some(path))) = chosen.await {
                    let _ = cx.background_executor().spawn(async move { std::fs::write(path, code) }).await;
                }
            })
            .detach();
        })
    }
}

fn extension(language: &str) -> &str {
    match language {
        "" => "txt",
        "typescript" => "ts",
        "javascript" => "js",
        "python" => "py",
        "rust" => "rs",
        "markdown" => "md",
        "bash" | "shell" | "zsh" => "sh",
        other => other,
    }
}

/// A language's sign: letters on a tile, or an icon.
#[derive(Clone, Copy)]
pub enum LanguageMark {
    Letters(&'static str),
    Icon(&'static str),
}

pub fn language(id: &str) -> (SharedString, LanguageMark) {
    let id = id.to_lowercase();
    let (label, mark) = match id.as_str() {
        "tsx" => ("TSX", "TS"),
        "jsx" => ("JSX", "JS"),
        "ts" | "typescript" => ("TypeScript", "TS"),
        "js" | "javascript" => ("JavaScript", "JS"),
        "py" | "python" => ("Python", "PY"),
        "rs" | "rust" => ("Rust", "RS"),
        "go" => ("Go", "GO"),
        "css" => ("CSS", "#"),
        "html" => ("HTML", "<>"),
        "json" => ("JSON", "{}"),
        "md" | "markdown" => ("Markdown", "MD"),
        "yaml" => ("YAML", "YM"),
        "bash" => ("Bash", ">_"),
        "sh" | "shell" => ("Shell", ">_"),
        "zsh" => ("Zsh", ">_"),
        "sql" => return ("SQL".into(), LanguageMark::Icon("database")),
        "diff" => return ("Diff".into(), LanguageMark::Icon("diff")),
        "" => return ("Text".into(), LanguageMark::Icon("file-code")),
        _ => return (id.to_uppercase().into(), LanguageMark::Icon("file-code")),
    };
    (label.into(), LanguageMark::Letters(mark))
}

pub fn language_mark(mark: LanguageMark, size: Pixels, cx: &App) -> AnyElement {
    match mark {
        LanguageMark::Icon(name) => icon(name, size.into()).into_any_element(),
        LanguageMark::Letters(letters) => {
            let unit = size / 24.;
            // The tile takes the color of the text around it, and its letters the window's ground.
            let ground = look(cx).background;
            let mut font = look(cx).sans.clone();
            font.weight = FontWeight::EXTRA_BOLD;
            let tile = gpui_kit::canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let color = window.text_style().color;
                    window.paint_quad(gpui_kit::fill(bounds.inset(unit * 2.), color).corner_radii(unit * 5.));
                    // The drawing is scaled as a whole on the web: its letters keep the shape and spacing of their own size.
                    let run = gpui_kit::TextRun { len: letters.len(), font, color: ground, background_color: None, underline: None, strikethrough: None };
                    let shape = |size: Pixels| window.text_system().shape_line(letters.into(), size, std::slice::from_ref(&run), None);
                    let (own, line) = (shape(px(10.5)).width * (unit / px(1.)), shape(unit * 10.5));
                    let count = letters.chars().count() as f32;
                    let width = own - unit * 0.3 * count;
                    let left = bounds.center().x - width / 2.;
                    spaced(&line, gpui_kit::point(left, bounds.top() + unit * 15.5), (width - line.width) / count, ground, window);
                },
            );
            div().relative().flex_none().size(size).child(tile.absolute().inset_0()).into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_reads_as_numbered_lines() {
        let (text, lines, after) = read_patch("@@ -3,2 +3,3 @@ fn\n a\n-b\n+c\n+d");
        assert_eq!((text.as_str(), after.as_str()), ("@@ -3,2 +3,3 @@ fn\na\nb\nc\nd", "a\nc\nd"));
        assert_eq!(lines, [(Line::Hunk, None, None), (Line::Code, Some(3), Some(3)), (Line::Remove, Some(4), None), (Line::Add, None, Some(4)), (Line::Add, None, Some(5))]);
    }

    #[test]
    fn a_fence_says_its_name_its_first_line_and_its_marked_lines() {
        let viewer = CodeViewer::fence("code", "diff", r#"title="src/a.TS" {1,3-5} startLine=10"#, "", false);
        assert_eq!((viewer.filename.as_deref(), &*viewer.language, viewer.first, viewer.numbers), (Some("src/a.TS"), "ts", Some(10), true));
        assert_eq!(viewer.marked, [1, 3, 4, 5]);
        let viewer = CodeViewer::fence("code", "rust", "showLineNumbers", "", false);
        assert_eq!((viewer.filename, &*viewer.language, viewer.first, viewer.numbers), (None, "rust", None, true));
    }
}
