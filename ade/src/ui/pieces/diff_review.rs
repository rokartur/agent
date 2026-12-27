use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::diff_review::{self, Author, DiffComment, DiffFile, DiffReview, Lines, Marks, Options, Side, Target, View, parse_patch};

const BEFORE: &str = include_str!("../../../web/look/pieces/diff_review.before.txt");
const AFTER: &str = include_str!("../../../web/look/pieces/diff_review.after.txt");
const PATCH: &str = include_str!("../../../web/look/pieces/diff_review.patch");

fn comment(id: &str, line: usize, text: &str) -> DiffComment {
    let target = Target { path: "src/store/cache.rs".into(), side: Side::New, start_side: Side::New, lines: Lines { start: line, end: line }, excerpt: "+".into() };
    DiffComment { id: id.into(), target, text: text.into(), created_at: 0, author: Author { name: "You".into(), image: None }, read_only: false }
}

fn review(width: f32, view: View, read_only: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let review = window.use_keyed_state("review", cx, |_, cx| {
        let mut review = DiffReview::new(Options { read_only, ..Options::default() }, cx);
        let mut files = vec![DiffFile { path: "src/store/cache.rs".into(), before: Some(BEFORE.into()), after: Some(AFTER.into()), ..DiffFile::default() }];
        files.extend(parse_patch(PATCH));
        review.set_view(Some(view), cx);
        review.set_files(files, cx);
        review.set_comments(vec![comment("one", 23, "Is this comment needed? It says what the next line does."), comment("two", 23, "Fine by me.\nLeave it.")], cx);
        review
    });
    div().w(px(width)).h(px(860.)).child(review).into_any_element()
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    review(1000., View::Unified, true, window, cx)
}

pub fn split(window: &mut Window, cx: &mut App) -> AnyElement {
    review(1200., View::Split, false, window, cx)
}

/// The long list without the caller's strips, with "Find in diff" at a line beside the end of the first 80.
pub fn find(window: &mut Window, cx: &mut App) -> AnyElement {
    let review = window.use_keyed_state("review", cx, |_, cx| {
        let line = |at: usize| format!("+{}line {at} of the cache{}\n", if at.is_multiple_of(7) { "\t" } else { "" }, if at.is_multiple_of(5) { "  " } else { "" });
        let patch = format!("--- /dev/null\n+++ b/long.txt\n@@ -0,0 +1,200 @@\n{}", (1..=200).map(line).collect::<String>());
        let mut review = DiffReview::new(Options { read_only: true, bare: true, large: usize::MAX, ..Options::default() }, cx);
        review.set_view(Some(View::Unified), cx);
        review.set_files(parse_patch(&patch), cx);
        let current = diff_review::find(review.files(), "cache").into_iter().nth(78);
        review.set_marks(Marks { needle: "cache".into(), current, whitespace: true, ..Marks::default() }, cx);
        review
    });
    div().w(px(700.)).h(px(600.)).child(review).into_any_element()
}
