//! The Changes row of the thread details card: what is compared, the lines added and removed, and on hover how many of
//! them are code, tests, mocks, generated files and docs. Ported from T3 Code (GitActionsControl.tsx and
//! ChangeBreakdownGrid.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
//! web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;
use std::time::Duration;

use ade_core::review::git::LineCounts;
use ade_host::shell::AppHandle;
use gpui_kit::base::Placement;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Hsla, Role, SharedString, Subscription, Task, Window, div, px};

use super::kind::{Kind, Lines, summarize};
use crate::i18n::tr;
use crate::look::{fade, look, mono_family, radius};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible, tabular};

/// Shows the review of the session.
type OpenDiff = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct ThreadChanges {
    counts: Held<Option<LineCounts>>,
    open: OpenDiff,
    focus: gpui_kit::FocusHandle,
    _looks: Task<()>,
    _seen: Subscription,
}

fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Code => "Code",
        Kind::Tests => "Tests",
        Kind::Mocks => "Mocks",
        Kind::Generated => "Generated",
        Kind::Docs => "Docs",
    }
}

/// With a comma between thousands.
fn full(count: u32) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// A count that fits the row: from a hundred thousand on in thousands or millions, with at most one decimal.
fn short(count: u32) -> String {
    if count < 100_000 {
        return full(count);
    }
    let units = [(1_000_000_000., "B"), (1_000_000., "M"), (1_000., "K")];
    let at = units.iter().position(|(size, _)| count as f64 >= *size).unwrap_or(2);
    // What rounds up to a thousand of its unit is one of the next.
    let tenths = |at: usize| (count as f64 / units[at].0 * 10.).round() / 10.;
    let at = if at > 0 && tenths(at) >= 1000. { at - 1 } else { at };
    format!("{}{}", tenths(at), units[at].1)
}

fn spoken(lines: Lines) -> String {
    format!("{} additions, {} deletions", full(lines.additions), full(lines.deletions))
}

impl ThreadChanges {
    pub fn new(session: String, open: impl Fn(&mut Window, &mut App) + 'static, cx: &mut Context<ThreadChanges>) -> ThreadChanges {
        let id = session.clone();
        let counts =
            query::query(format!("thread-changes/{session}"), move |app: AppHandle| ade_host::review::commands::review_line_counts(app.state(), id.clone()), cx).fresh_for(Duration::from_secs(5), cx);
        let seen = query::watch(&counts, cx);
        let looks = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(15)).await;
                if this.update(cx, |this: &mut ThreadChanges, cx| this.counts.update(cx, |counts, cx| counts.refetch(cx))).is_err() {
                    return;
                }
            }
        });
        ThreadChanges { counts, open: Rc::new(open), focus: cx.focus_handle(), _looks: looks, _seen: seen }
    }
}

/// The table of the tooltip: each kind with its lines, then all of them.
fn table(kinds: &[(Kind, Lines)], total: Lines, cx: &App) -> gpui_kit::Div {
    let look = look(cx);
    let rows: Vec<(&'static str, Lines)> = kinds.iter().map(|(kind, lines)| (label(*kind), *lines)).chain([("Total", total)]).collect();
    let cell = |at: usize, words: String| div().when(at + 1 == rows.len(), |cell| cell.pt(px(5.))).child(words);
    let column = |color: Option<Hsla>, words: &dyn Fn(Lines, &'static str) -> String| {
        let cells: Vec<_> = rows.iter().enumerate().map(|(at, (name, lines))| cell(at, words(*lines, name)).when(color.is_some(), |cell| cell.flex().justify_end())).collect();
        div().flex().flex_col().gap(px(4.)).when_some(color, |column, color| column.text_color(color)).children(cells)
    };
    let rule = div().absolute().left_0().right_0().bottom(px(22.)).h(px(1.)).bg(look.border);
    div()
        .relative()
        .flex()
        .gap(px(16.))
        .py(px(2.))
        .font_features(tabular())
        .child(column(None, &|_, name| name.into()))
        .child(div().font_family(mono_family(cx)).child(column(Some(look.success), &|lines, _| format!("+{}", full(lines.additions)))))
        .child(div().font_family(mono_family(cx)).child(column(Some(look.danger), &|lines, _| format!("-{}", full(lines.deletions)))))
        .child(rule)
}

impl Render for ThreadChanges {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ThreadChanges>) -> impl IntoElement {
        let Some(counts) = self.counts.data(cx).and_then(|counts| (**counts).clone()) else { return gpui_kit::Empty.into_any_element() };
        let (total, kinds) = summarize(&counts.files);
        let base: SharedString = counts.base.as_ref().map_or_else(|| "Uncommitted".into(), |base| format!("vs {base}").into());
        let name = [format!("Changes, {base}: {}", spoken(total))].into_iter().chain(kinds.iter().map(|(kind, lines)| format!("{}: {}", label(*kind), spoken(*lines)))).collect::<Vec<_>>().join(". ");
        let look = look(cx).clone();
        let over = if look.dark { fade(gpui_kit::white(), 0.08) } else { fade(gpui_kit::black(), 0.035) };
        let open = self.open.clone();
        let side = |sign: &str, count: u32, color| div().text_color(if count > 0 { color } else { look.text_muted }).child(format!("{sign}{}", short(count)));
        let numbers = div()
            .ml_auto()
            .flex()
            .flex_none()
            .items_baseline()
            .gap(px(8.))
            .pl(px(8.))
            .font_family(mono_family(cx))
            .font_features(tabular())
            .child(side("+", total.additions, look.success))
            .child(side("-", total.deletions, look.danger));
        let words = div()
            .flex()
            .min_w_0()
            .flex_1()
            .items_baseline()
            .gap(px(6.))
            .child(div().flex_none().child(tr("Changes", cx)))
            .when(counts.base.is_some(), |words| words.child(div().min_w_0().truncate().font_weight(gpui_kit::FontWeight::NORMAL).text_color(look.text_muted).child(base.clone())))
            .child(numbers);
        let row = crate::look::page::text(div(), 500, 13., 18.)
            .id("changes")
            .role(Role::Button)
            .aria_label(name)
            .track_focus(&self.focus.clone().tab_stop(true))
            .relative()
            .flex()
            .w_full()
            .h(px(32.))
            .items_center()
            .gap(px(10.))
            .rounded(radius::LG)
            .px(px(10.))
            .cursor_pointer()
            .text_color(fade(look.foreground, 0.8))
            .hover(move |row| row.bg(over))
            .transition_eased(std::time::Duration::ZERO)
            .press_pace(gpui_kit::PressPace::Even(std::time::Duration::from_millis(150)))
            .active(|row| row.scale(0.97))
            .on_click(move |_, window, cx| open(window, cx))
            .when(focus_visible(&self.focus, window), |row| row.child(focus_ring(radius::LG, 0., 1., cx)))
            .child(icon("file-text", 16.).text_color(look.text_muted))
            .child(words);
        if kinds.is_empty() {
            return row.into_any_element();
        }
        Tooltip::rich(move |_, cx| table(&kinds, total, cx)).side(Placement::Left).focus(&self.focus).max_w(px(320.)).px(px(8.)).py(px(4.)).on(row).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_as_in_american_english() {
        assert_eq!([full(0), full(999), full(1000), full(1234567)], ["0", "999", "1,000", "1,234,567"]);
        assert_eq!([short(99_999), short(100_000), short(123_456), short(999_960), short(1_250_000)], ["99,999", "100K", "123.5K", "1M", "1.3M"]);
    }
}
