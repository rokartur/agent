//! `<input type="checkbox">` as Chromium draws it on macOS: some places of the web interface leave it to the browser.

use std::rc::Rc;

use gpui_kit::base::{self, CheckboxState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, Div, ElementId, FocusHandle, Hsla, Interactivity, PathBuilder, Pixels, SharedString, Stateful, StyleRefinement, Window, canvas, div, point, px, rgb};

use super::{focus_ring, focus_visible, part};
use crate::look::look;

/// The box alone, or a `<label>` around it and its text, which takes the press too. Styles and events are the label's.
#[derive(IntoElement)]
pub struct NativeCheck {
    id: ElementId,
    name: SharedString,
    state: CheckboxState,
    disabled: bool,
    side: f32,
    drop: f32,
    accent: Option<Hsla>,
    focus: Option<FocusHandle>,
    row: Stateful<Div>,
    label: Vec<AnyElement>,
    change: Rc<dyn Fn(bool, &mut Window, &mut App)>,
}

impl NativeCheck {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> NativeCheck {
        let id = id.into();
        NativeCheck {
            row: div().id(part(&id, "label")).flex().items_center().gap(px(8.)),
            id,
            name: name.into(),
            state: if on { CheckboxState::Checked } else { CheckboxState::Unchecked },
            disabled: false,
            side: 13.,
            drop: 0.,
            accent: None,
            focus: None,
            label: Vec::new(),
            change: Rc::new(change),
        }
    }

    /// Neither on nor off: some of what it stands for is.
    pub fn indeterminate(mut self, indeterminate: bool) -> NativeCheck {
        if indeterminate {
            self.state = CheckboxState::Indeterminate;
        }
        self
    }

    pub fn disabled(mut self, disabled: bool) -> NativeCheck {
        self.disabled = disabled;
        self
    }

    /// Its width and height, 13 px without it.
    pub fn side(mut self, side: f32) -> NativeCheck {
        self.side = side;
        self
    }

    /// `accent-color`: what fills it while it is on.
    pub fn accent(mut self, color: Hsla) -> NativeCheck {
        self.accent = Some(color);
        self
    }

    /// The caller's own handle in place of one it keeps itself.
    pub fn focus(mut self, focus: &FocusHandle) -> NativeCheck {
        self.focus = Some(focus.clone());
        self
    }

    /// What stands after it in its label.
    pub fn label(mut self, label: impl IntoElement) -> NativeCheck {
        self.label.push(div().min_w_0().child(label).into_any_element());
        self
    }

    /// The label is a line of text of 14/20 px, in which the box stands as a letter does: `<label><input> Text</label>`.
    pub fn inline(mut self) -> NativeCheck {
        self.drop = 2.;
        self.row = self.row.items_start().gap(px(3.9));
        self
    }
}

impl Styled for NativeCheck {
    fn style(&mut self) -> &mut StyleRefinement {
        self.row.style()
    }
}

impl InteractiveElement for NativeCheck {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.row.interactivity()
    }
}

/// Its look at rest, under the pointer and pressed: the fill, or the frame while it is off.
struct Inks {
    ground: Hsla,
    paint: [Hsla; 3],
    mark: Hsla,
}

fn inks(on: bool, disabled: bool, dark: bool, accent: Option<Hsla>) -> Inks {
    let of = |hex: u32| Hsla::from(rgb(hex));
    // Chromium moves a color of the page's own by this much away from the mark's, and towards it.
    let moved = |color: Hsla, by: f32| Hsla { l: (color.l + by).clamp(0., 1.), ..color };
    let (ground, paint, mark) = match (disabled, on, dark) {
        (true, false, false) => (0xf7f7f7, [0xd0d0d0; 3], 0xf7f7f7),
        (true, true, false) => (0xd0d0d0, [0xd0d0d0; 3], 0xececec),
        (true, false, true) => (0x282828, [0x626262; 3], 0x282828),
        (true, true, true) => (0x757575, [0x757575; 3], 0x525252),
        (false, false, false) => (0xffffff, [0x767676, 0x4f4f4f, 0x8d8d8d], 0xffffff),
        (false, false, true) => (0x3b3b3b, [0x858585, 0xacacac, 0x6e6e6e], 0x3b3b3b),
        (false, true, false) => (0x0075ff, [0x0075ff, 0x005cc8, 0x3793ff], 0xffffff),
        (false, true, true) => (0x99c8ff, [0x99c8ff, 0xd1e6ff, 0x61a9ff], 0x3b3b3b),
    };
    let paint = match accent.filter(|_| on && !disabled) {
        Some(accent) => {
            let by = if dark { 0.11 } else { -0.11 };
            [accent, moved(accent, by), moved(accent, -by)]
        }
        None => paint.map(of),
    };
    Inks { ground: of(ground), paint, mark: of(mark) }
}

/// The check, or the dash, in a box 13 px wide.
fn mark(state: CheckboxState, color: Hsla) -> impl IntoElement {
    const CHECK: [(f32, f32); 6] = [(1.818, 7.193), (3.28, 5.795), (5.108, 7.619), (9.57, 2.036), (11.27, 3.171), (5.309, 10.625)];
    let draw = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let scale = f32::from(bounds.size.width) / 13.;
        let mut path = PathBuilder::fill();
        path.add_polygon(&CHECK.map(|(x, y)| bounds.origin + point(px(x * scale), px(y * scale))), true);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    match state {
        CheckboxState::Indeterminate => div().absolute().top(px(5.5)).left(px(2.5)).w(px(8.)).h(px(2.)).rounded(px(0.5)).bg(color).into_any_element(),
        _ => canvas(|_, _, _| (), draw).absolute().inset_0().into_any_element(),
    }
}

impl RenderOnce for NativeCheck {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus.clone().unwrap_or_else(|| window.use_keyed_state(part(&self.id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone());
        let ring = (focus_visible(&focus, window) && !self.disabled).then(|| focus_ring(px(0.), 0., 1., cx));
        let on = self.state != CheckboxState::Unchecked;
        let Inks { ground, paint: [rest, over, down], mark: ink } = inks(on, self.disabled, look(cx).dark, self.accent);
        let group: SharedString = format!("native check {:?}", self.id).into();
        let dye = move |style: StyleRefinement, color: Hsla| if on { style.bg(color) } else { style.border_color(color) };
        let face = div()
            .id(part(&self.id, "face"))
            .absolute()
            .inset_0()
            .map(|face| if on { face.rounded(px(2.)).bg(rest) } else { face.rounded(px(2.5)).border_1().border_color(rest).bg(ground) })
            .when(!self.disabled, |face| face.group_hover(group.clone(), move |style| dye(style, over)).group_active(group.clone(), move |style| dye(style, down)));
        let (next, labelled) = (self.state != CheckboxState::Checked, !self.label.is_empty());
        let (change, pressed) = (self.change.clone(), self.change);
        let square = base::Checkbox::new(self.id)
            .state(self.state)
            .disabled(self.disabled)
            .track_focus(&focus)
            .accessibility_label(self.name)
            .relative()
            .flex_none()
            .mt(px(self.drop))
            .size(px(self.side))
            .on_change(move |_, _, window, cx| {
                // Or its label would take the same click for one of its own.
                cx.stop_propagation();
                change(next, window, cx)
            })
            .child(face)
            .when(on, |square| square.child(mark(self.state, ink)))
            .children(ring);
        if !labelled {
            return square.group(group).into_any_element();
        }
        self.row.group(group).child(square).children(self.label).when(!self.disabled, |row| row.on_click(move |_, window, cx| pressed(next, window, cx))).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, size};

    use super::*;
    use crate::look;

    type Heard = Rc<RefCell<Vec<bool>>>;

    struct Page(Heard);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            let heard = self.0.clone();
            div().size_full().flex().flex_col().child(NativeCheck::new("one", "One", false, move |on, _, _| heard.borrow_mut().push(on)).h(px(20.)).label("One of them"))
        }
    }

    #[gpui_kit::test]
    fn a_press_changes_it_once_on_the_box_and_on_the_label(cx: &mut TestAppContext) {
        let heard = Heard::default();
        let own = heard.clone();
        cx.update(gpui_kit::init);
        let window = cx.open_window(size(px(200.), px(100.)), |window, cx| {
            look::install(look::Choice { reduced_motion: true, ..look::Choice::default() }, window, cx);
            Page(own)
        });
        let mut drawn = VisualTestContext::from_window(window.into(), cx);
        for (x, times) in [(6., 1), (60., 2)] {
            drawn.run_until_parked();
            drawn.simulate_click(point(px(x), px(10.)), Modifiers::default());
            assert_eq!(*heard.borrow(), vec![true; times], "at {x}");
        }
    }
}
