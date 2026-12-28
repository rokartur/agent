//! Agent's icon on the appearance page: its mark or a bot's figure, the color, the eyes, and how near it stands. And
//! the accent, which has the same colors (`appearance-icons.tsx`).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, Hsla, KeyDownEvent, RenderImage, Role, SharedString, Subscription, Task, Toggled, Window, div, img, linear_color_stop, linear_gradient, svg,
};
use image::{Frame, Rgba, RgbaImage};

use super::cards::step_of;
use super::controls::{Lines, choice, plain_row, row, section};
use super::icons::{self, Distance, Icon, Mood, Shape, Tone};
use super::model::rows;
use super::page::AppearancePage;
use super::{appearance, icon_drawing, set};
use crate::look::page::px;
use crate::look::{color, look};
use crate::ui::kit::{focus_ring, focus_visible, tooltip};

/// How large a cell shows an icon.
const CELL: f32 = 60.;

/// The pictures of the cells, one for each shape.
pub(super) struct Pictures {
    cells: Vec<Cell>,
}

#[derive(Default)]
struct Cell {
    shown: Option<((Icon, u32), Arc<RenderImage>)>,
    /// The picture last asked for: the one before it stays until this one is drawn.
    drawing: Option<((Icon, u32), Task<()>)>,
}

impl Pictures {
    pub fn new(cx: &mut Context<Self>) -> Pictures {
        cx.on_release(|pictures, cx| {
            for (_, image) in pictures.cells.iter_mut().filter_map(|cell| cell.shown.take()) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Pictures { cells: Shape::all().map(|_| Cell::default()).collect() }
    }

    /// Sees to it that the cell `at` shows `wanted`, now or once it is drawn.
    fn want(&mut self, at: usize, wanted: (Icon, u32), cx: &mut Context<Self>) {
        let cell = &mut self.cells[at];
        let coming = cell.drawing.as_ref().map(|(coming, _)| coming).or(cell.shown.as_ref().map(|(shown, _)| shown));
        if coming == Some(&wanted) {
            return;
        }
        let svg = cx.svg_renderer();
        let drawn = cx.background_spawn(async move {
            let mut picture = icons::picture(wanted.0, wanted.1, &svg)?;
            // The renderer takes blue first.
            picture.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
            Ok::<_, String>(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
        });
        let task = cx.spawn(async move |this, cx| {
            let drawn = drawn.await;
            let _ = this.update(cx, |this, cx| {
                let cell = &mut this.cells[at];
                cell.drawing = None;
                match drawn {
                    Ok(image) => {
                        if let Some((_, old)) = cell.shown.replace((wanted, image)) {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                    }
                    Err(error) => eprintln!("ade: the app icon {} is not shown: {error}", wanted.0),
                }
            });
        });
        cell.drawing = Some((wanted, task));
    }
}

/// What the pickers keep: which radio has the focus, and the pictures.
pub(super) struct Picker {
    radios: HashMap<&'static str, Vec<FocusHandle>>,
    pictures: Entity<Pictures>,
    _drawn: Subscription,
}

impl Picker {
    pub fn new(cx: &mut Context<AppearancePage>) -> Picker {
        let pictures = cx.new(Pictures::new);
        let drawn = cx.observe(&pictures, |_, _, cx| cx.notify());
        Picker { radios: HashMap::new(), pictures, _drawn: drawn }
    }
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn label_of(tone: Tone) -> String {
    match tone {
        Tone::White => "White on black".into(),
        Tone::Black => "Black on white".into(),
        tone => capital(tone.name()),
    }
}

fn ink(text: &str) -> Hsla {
    color::hsla(color::parse(text, &|_| None).unwrap_or_default())
}

/// A dot of `side` px in the colors of `tone`: the gradient is as high as what is within the border.
fn dot(tone: Tone, side: f32, cx: &App) -> gpui_kit::Div {
    let [top, bottom] = tone.colors().map(ink);
    div().relative().size(px(side)).rounded_full().border_1().border_color(look(cx).border_strong).bg(linear_gradient(
        180.,
        linear_color_stop(top, 1. / side),
        linear_color_stop(bottom, 1. - 1. / side),
    ))
}

/// `conic-gradient(red, yellow, lime, aqua, blue, magenta, red)`: a turn through the hues.
fn any_color() -> Arc<RenderImage> {
    static WHEEL: LazyLock<Arc<RenderImage>> = LazyLock::new(|| {
        const SIDE: u32 = 88;
        let middle = SIDE as f32 / 2. - 0.5;
        let wheel = RgbaImage::from_fn(SIDE, SIDE, |x, y| {
            let turn = (x as f32 - middle).atan2(middle - y as f32) / std::f32::consts::TAU;
            let [r, g, b, a] = color::of(gpui_kit::hsla(turn.rem_euclid(1.), 1., 0.5, 1.)).map(|channel| (channel * 255.).round() as u8);
            Rgba([b, g, r, a])
        });
        Arc::new(RenderImage::new(vec![Frame::new(wheel)]))
    });
    WHEEL.clone()
}

/// One of a group: what it is called, whether it is the one, and what it does when it is chosen.
struct Radio<'a> {
    name: String,
    checked: bool,
    choose: Box<dyn Fn(&mut AppearancePage, &mut Context<AppearancePage>) + 'static>,
    draw: &'a dyn Fn(&mut Window, &mut App) -> AnyElement,
}

impl<'a> Radio<'a> {
    /// One that chooses `icon`.
    fn of(name: String, icon: Icon, current: Icon, draw: &'a dyn Fn(&mut Window, &mut App) -> AnyElement) -> Radio<'a> {
        Radio { name, checked: icon == current, choose: Box::new(move |page, cx| page.take_icon(icon, cx)), draw }
    }
}

impl AppearancePage {
    fn radios(&mut self, label: &'static str, radios: Vec<Radio>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let handles = self.icons.radios.entry(label).or_insert_with(|| radios.iter().map(|_| cx.focus_handle()).collect()).clone();
        let buttons: Vec<AnyElement> = radios
            .into_iter()
            .enumerate()
            .map(|(at, Radio { name, checked, choose, draw })| {
                let (focus, all) = (&handles[at], handles.clone());
                let ring = focus_visible(focus, window).then(|| focus_ring(px(20.), 0., 1., cx));
                let drawn = draw(window, cx);
                let look = look(cx);
                let (over, name) = (look.surface_muted, SharedString::from(name));
                let button = gpui_kit::base::Button::new((label, at))
                    .track_focus(focus)
                    .tab_stop(checked)
                    .role(Role::RadioButton)
                    .accessibility_label(name.clone())
                    .aria_toggled(if checked { Toggled::True } else { Toggled::False })
                    .relative()
                    .flex()
                    .flex_none()
                    .p(px(5.))
                    .rounded(px(20.))
                    .cursor_pointer()
                    .hover(move |style| style.bg(over))
                    .on_click(cx.listener(move |page, _, _, cx| choose(page, cx)))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let Some(way) = step_of(&event.keystroke.key).filter(|_| !event.keystroke.modifiers.modified()) else { return };
                        cx.stop_propagation();
                        all[(at as isize + way).rem_euclid(all.len() as isize) as usize].focus(window, cx);
                    })
                    // An inset shadow, so it lies under what the button holds.
                    .children(checked.then(|| div().absolute().inset_0().rounded(px(20.)).border(px(2.)).border_color(look.accent)))
                    .child(drawn)
                    .children(ring);
                tooltip::title(button, name).into_any_element()
            })
            .collect();
        div().id(label).role(Role::RadioGroup).aria_label(label).data("class", "appearance-icons").flex().flex_wrap().gap(px(4.)).children(buttons).into_any_element()
    }

    pub(super) fn accents(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = appearance(cx).store.settings().accent;
        let draws: Vec<_> = std::iter::once(None)
            .chain(Tone::accents().iter().copied().map(Some))
            .map(|tone| {
                let draw = move |_: &mut Window, cx: &mut App| match tone {
                    Some(tone) => dot(tone, 22., cx).into_any_element(),
                    None => {
                        let wheel = img(any_color()).absolute().inset(px(-1.)).size(px(22.)).rounded_full();
                        div().relative().size(px(22.)).rounded_full().border_1().border_color(look(cx).border_strong).child(wheel).into_any_element()
                    }
                };
                (tone, draw)
            })
            .collect();
        let radios = draws
            .iter()
            .map(|(tone, draw)| {
                let (tone, name) = (*tone, capital(tone.map_or("auto", Tone::name)));
                let said = format!("{name} is the accent color.");
                let choose = move |page: &mut AppearancePage, cx: &mut Context<AppearancePage>| {
                    let _ = set(cx, |settings| settings.accent = tone);
                    page.say(said.clone(), cx);
                };
                Radio { name, checked: tone == current, choose: Box::new(choose), draw }
            })
            .collect();
        self.radios("Accent color", radios, window, cx)
    }

    /// Chooses `next` as the app icon.
    fn take_icon(&mut self, next: Icon, cx: &mut Context<Self>) {
        let _ = set(cx, |settings| settings.app_icon = next);
        let Icon { shape, tone, distance, mood } = next;
        self.say(format!("{}, {}, {}, {} is the app icon.", capital(shape.name()), label_of(tone), mood.name(), distance.name()), cx);
    }

    pub(super) fn app_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = appearance(cx).store.settings().app_icon;
        let side = (f32::from(px(CELL)) * window.scale_factor()).round() as u32;
        let pictures = self.icons.pictures.clone();
        let shapes: Vec<_> = Shape::all().map(|shape| Icon { shape, ..current }).collect();
        pictures.update(cx, |pictures, cx| {
            for (at, icon) in shapes.iter().enumerate() {
                pictures.want(at, (*icon, side), cx);
            }
        });
        let draws: Vec<_> = (0..shapes.len())
            .map(|at| {
                let image = pictures.read(cx).cells[at].shown.as_ref().map(|(_, image)| image.clone());
                move |_: &mut Window, _: &mut App| div().id("picture").data("class", "appearance-icon").size(px(CELL)).children(image.clone().map(|image| img(image).size_full())).into_any_element()
            })
            .collect();
        let radios = shapes.iter().zip(&draws).map(|(icon, draw)| Radio::of(capital(icon.shape.name()), *icon, current, draw)).collect();
        let shapes = self.radios("App icon", radios, window, cx);

        let draws: Vec<_> = Tone::ALL.iter().copied().map(|tone| (tone, move |_: &mut Window, cx: &mut App| dot(tone, 22., cx).into_any_element())).collect();
        let radios = draws.iter().map(|(tone, draw)| Radio::of(label_of(*tone), Icon { tone: *tone, ..current }, current, draw)).collect();
        let tones = self.radios("App icon color", radios, window, cx);

        let face = |mood: Mood| {
            move |_: &mut Window, cx: &mut App| {
                let eyes = svg().path(format!("faces/{}.svg", mood.name())).size_full().text_color(ink(icon_drawing::eye_color(current.tone)));
                dot(current.tone, 30., cx).child(eyes).into_any_element()
            }
        };
        let draws: Vec<_> = Mood::ALL.iter().copied().map(|mood| (mood, face(mood))).collect();
        let radios = draws.iter().map(|(mood, draw)| Radio::of(capital(mood.name()), Icon { mood: *mood, ..current }, current, draw)).collect();
        let moods = self.radios("App icon eyes", radios, window, cx);

        let page = cx.weak_entity();
        let distance = choice(
            "App icon distance",
            &[(Distance::Close, "Close"), (Distance::Medium, "Medium"), (Distance::Far, "Far")],
            current.distance,
            move |distance, _, cx| {
                let _ = page.update(cx, |page, cx| page.take_icon(Icon { distance, ..current }, cx));
            },
            cx,
        );
        let lines = Lines::default().row(plain_row(true).children([shapes, tones, moods])).row(row(None, "Distance", "How near the figure stands.", distance, window, cx));
        section("App icon", Some(rows::APP_ICON), lines, window, cx)
    }
}
