//! An edit as the conversation recorded it (`recorded-diff.tsx`): it stays readable when Git no longer has the file.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, div, px};

use super::model::recorded;
use crate::look::{fade, look, mono_family, radius};
use crate::ui::forge::parts::xs;
use crate::ui::nav::DiffRequest;

pub fn view(change: &DiffRequest, cx: &App) -> AnyElement {
    let look = look(cx);
    let (old, new) = (change.old.as_deref().unwrap_or_default(), change.new.as_deref().unwrap_or_default());
    let row = |(mark, line): (char, &str)| {
        let (ground, color) = match mark {
            '-' => (Some(fade(look.danger, 0.15)), look.danger),
            '+' => (Some(fade(look.success, 0.15)), look.success),
            _ => (None, look.text_secondary),
        };
        div().px(px(8.)).whitespace_nowrap().when_some(ground, |row, ground| row.bg(ground)).text_color(color).child(format!("{mark} {line}"))
    };
    xs(div())
        .id("recorded")
        .flex()
        .flex_col()
        .items_start()
        .overflow_x_scroll()
        .rounded(radius::MD)
        .bg(look.surface_muted)
        .font_family(mono_family(cx))
        .child(div().flex().w_full().items_center().px(px(8.)).py(px(4.)).child(div().min_w_0().flex_1().truncate().text_color(look.text_secondary).child(change.path.clone())))
        // As wide as its widest line, so that all of it can be scrolled to.
        .child(div().flex().flex_col().flex_none().min_w_full().children(recorded(old, new).into_iter().map(row)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, Context, Render, TestAppContext, Window, size};

    use super::*;

    struct Page(DiffRequest);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(view(&self.0, cx))
        }
    }

    #[gpui_kit::test]
    fn a_long_line_is_scrolled_to_its_end(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let change = DiffRequest { owner: "t1".into(), path: "a.rs".into(), old: Some("one\n".into()), new: Some(format!("{}\n", "long ".repeat(200))) };
        let window: AnyWindowHandle = cx
            .open_window(size(px(500.), px(300.)), |window, cx| {
                crate::look::install(Default::default(), window, cx);
                let page = cx.new(|_| Page(change));
                Root::new(page, window, cx)
            })
            .into();
        let most = cx
            .update_window(window, |_, window, cx| {
                window.inspect(true);
                window.render_frame(cx);
                window.inspected().iter().filter_map(|node| node.scroll).fold(px(0.), |all, (_, most)| all.max(most.x))
            })
            .unwrap();
        assert!(most > px(1000.), "{most:?}");
    }
}
