//! What a theme's CSS says of single elements, as styles of this engine: colors, a background, borders, corners, an
//! outline, opacity and the font. A declaration it has no style for is left out and named, for the editor to say so.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use gpui_kit::{
    AbsoluteLength, BackgroundPicture, BorderStyle, DefiniteLength, ElementOutline, Fill, FontFallbacks, FontStyle, FontWeight, PictureSize, StyleRefinement, linear_color_stop, linear_gradient, px,
    relative,
};

use super::{MAX_BYTES, MAX_CHAIN, length};
use crate::look::color::{self, Color};
use crate::look::elements::{Elements, Hook};

/// The variable the background image of a published theme is shown with, and the number its picture has.
pub const THEME_VARIABLE: &str = "--theme-background-image";
pub const THEME_PICTURE: u64 = 1;
const THEME_URL: &str = "url(#theme-background-image)";

/// One declaration for an element. They come in the order of the cascade.
#[derive(Clone, Debug, PartialEq)]
pub struct Declared {
    pub hook: Hook,
    pub name: String,
    pub value: String,
    pub important: bool,
    /// Whether the conditions around it hold now.
    pub holds: bool,
    /// Where it stands in the text, and the rule it is in.
    pub at: usize,
    pub selector: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dressed {
    pub elements: Elements,
    /// The pictures the CSS carries in itself, by their numbers.
    pub pictures: BTreeMap<u64, String>,
    /// What has no style here, and where it stands in the text.
    pub skipped: Vec<(usize, String)>,
}

/// `variable` is the text of a variable, and `families` those of a list of fonts that can be drawn with.
pub fn dress(declared: &[Declared], variable: &dyn Fn(&str) -> Option<String>, families: &dyn Fn(&str) -> Vec<String>) -> Dressed {
    let mut out = Dressed::default();
    let mut drafts: BTreeMap<Hook, [Draft; 2]> = BTreeMap::new();
    for one in declared {
        let mut tried = Draft::default();
        let drafts = drafts.entry(one.hook).or_default();
        let draft = if one.holds { &mut drafts[usize::from(one.important)] } else { &mut tried };
        let read = filled(&one.value, variable).and_then(|value| draft.declare(&one.name, value.trim(), families, &mut out.pictures));
        if read.is_none() {
            out.skipped.push((one.at, format!("{}: {}", one.selector, one.name)));
        }
    }
    for (hook, [plain, important]) in drafts {
        let over = if important.ground == Ground::default() { important.style } else { important.ground.over(&plain.ground).painted(important.style) };
        let rules = crate::look::elements::Rules { style: plain.ground.painted(plain.style), over };
        if rules != Default::default() {
            out.elements.insert(hook, rules);
        }
    }
    out
}

/// `text` with the text of every variable in its place; None when one is not set, or they never end.
fn filled(text: &str, variable: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    fn fill(text: &str, variable: &dyn Fn(&str) -> Option<String>, depth: usize, left: &mut usize) -> Option<String> {
        *left = left.checked_sub(text.len() + 1)?;
        if depth > MAX_CHAIN {
            return None;
        }
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = start_of_var(rest) {
            let inside = &rest[at + 4..];
            let end = closing(inside)?;
            out += &rest[..at];
            let (name, or) = inside[..end].split_once(',').map_or((&inside[..end], None), |(name, or)| (name, Some(or)));
            let name = name.trim();
            let value = variable(name).and_then(|value| fill(&value, variable, depth + 1, left));
            let value = match (value, or) {
                (Some(value), _) => value,
                (None, Some(or)) => fill(or.trim(), variable, depth + 1, left)?,
                // A theme without a picture, or one that is not read yet, shows what else the rule paints.
                (None, None) if name == THEME_VARIABLE => "none".into(),
                (None, None) => return None,
            };
            out += &value;
            rest = &inside[end + 1..];
        }
        Some(out + rest)
    }
    fill(text, variable, 0, &mut (4 * MAX_BYTES))
}

/// Where a `var(` begins that is no end of another name.
fn start_of_var(text: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    let own = |at: &usize| !lower[..*at].ends_with(|letter: char| letter.is_ascii_alphanumeric() || "-_".contains(letter));
    lower.match_indices("var(").map(|(at, _)| at).find(own)
}

/// Where the bracket closes that was open before `text`.
fn closing(text: &str) -> Option<usize> {
    let (mut depth, mut quote) = (0, None);
    for (at, letter) in text.char_indices() {
        match letter {
            _ if quote == Some(letter) => quote = None,
            _ if quote.is_some() => {}
            '"' | '\'' => quote = Some(letter),
            '(' => depth += 1,
            ')' if depth == 0 => return Some(at),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The words of a value; what is in brackets or quotes is one, and a `/` is a word of its own.
fn words(text: &str) -> Vec<&str> {
    let (mut words, mut start, mut depth, mut quote) = (Vec::new(), 0, 0_i32, None);
    for (at, letter) in text.char_indices() {
        match letter {
            _ if quote == Some(letter) => quote = None,
            _ if quote.is_some() => {}
            '"' | '\'' => quote = Some(letter),
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth > 0 => {}
            '/' => {
                words.extend([&text[start..at], "/"]);
                start = at + 1;
            }
            _ if letter.is_whitespace() => {
                words.push(&text[start..at]);
                start = at + letter.len_utf8();
            }
            _ => {}
        }
    }
    words.push(&text[start..]);
    words.retain(|word| !word.is_empty());
    words
}

fn color_of(text: &str) -> Option<Color> {
    color::parse(text, &|_| None)
}

/// A length without a sign or a share of anything, kept in what an interface can bear.
fn size(text: &str, most: f32) -> Option<AbsoluteLength> {
    (!text.contains('%')).then(|| length(text, &BTreeMap::new()))?.map(|size| px(size.min(most)).into())
}

fn share(text: &str) -> Option<f32> {
    let share = text.strip_suffix('%')?.trim().parse::<f32>().ok()? / 100.;
    share.is_finite().then_some(share)
}

/// The widest line around an element, and the roundest corner.
const LINE: f32 = 24.;
const CORNER: f32 = 200.;

enum Line {
    None,
    Drawn(BorderStyle),
}

fn line(word: &str) -> Option<Line> {
    match word {
        "none" | "hidden" => Some(Line::None),
        "solid" => Some(Line::Drawn(BorderStyle::Solid)),
        "dashed" => Some(Line::Drawn(BorderStyle::Dashed)),
        _ => None,
    }
}

fn width(word: &str) -> Option<AbsoluteLength> {
    match word {
        "thin" => Some(px(1.).into()),
        "medium" => Some(px(3.).into()),
        "thick" => Some(px(5.).into()),
        _ => size(word, LINE),
    }
}

/// `2px solid red`, its parts in any order. One without a style is no line.
fn drawn_line(value: &str) -> Option<(AbsoluteLength, Line, Option<Color>)> {
    let (mut wide, mut style, mut ink) = (None, None, None);
    for word in words(value) {
        if style.is_none()
            && let Some(found) = line(&word.to_ascii_lowercase())
        {
            style = Some(found);
        } else if wide.is_none()
            && let Some(found) = width(word)
        {
            wide = Some(found);
        } else if ink.is_none() {
            ink = Some(color_of(word)?);
        } else {
            return None;
        }
    }
    let style = style.unwrap_or(Line::None);
    let wide = if matches!(style, Line::None) { px(0.).into() } else { wide.unwrap_or(px(3.).into()) };
    Some((wide, style, ink))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Picture {
    None,
    Number(u64),
    Gradient(f32, [(Color, f32); 2]),
}

/// The parts of `background`; None is one no rule sets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ground {
    color: Option<Color>,
    picture: Option<Picture>,
    size: Option<PictureSize>,
    position: Option<(f32, f32)>,
    repeat: Option<(bool, bool)>,
}

impl Ground {
    fn over(self, under: &Ground) -> Ground {
        Ground {
            color: self.color.or(under.color),
            picture: self.picture.or(under.picture),
            size: self.size.or(under.size),
            position: self.position.or(under.position),
            repeat: self.repeat.or(under.repeat),
        }
    }

    fn painted(self, mut style: StyleRefinement) -> StyleRefinement {
        style.background = self.color.map(|color| Fill::from(color::hsla(color)));
        match self.picture {
            None => {}
            Some(Picture::None) => style.picture = Some(BackgroundPicture::default()),
            Some(Picture::Number(id)) => {
                let (size, position, repeat) = (self.size.unwrap_or_default(), self.position.unwrap_or_default(), self.repeat.unwrap_or((true, true)));
                style.picture = Some(BackgroundPicture { id, size, position, repeat });
            }
            Some(Picture::Gradient(angle, stops)) => {
                // An element has one paint here, so the color under the gradient is mixed into it.
                let under = self.color.unwrap_or_default();
                let [from, to] = stops.map(|(color, at)| linear_color_stop(color::hsla(laid(color, under)), at));
                style.background = Some(linear_gradient(angle, from, to).into());
                style.picture = Some(BackgroundPicture::default());
            }
        }
        style
    }

    fn read(value: &str, pictures: &mut BTreeMap<u64, String>) -> Option<Ground> {
        let mut ground = Ground { color: Some([0.; 4]), picture: Some(Picture::None), size: Some(PictureSize::Natural), position: Some((0., 0.)), repeat: Some((true, true)) };
        let (mut place, mut big, mut behind) = (Vec::new(), Vec::new(), false);
        for word in words(value) {
            if word == "/" {
                behind = true;
            } else if let Some(found) = repeat(word) {
                ground.repeat = Some(found);
            } else if behind && big.len() < 2 && (share(word).is_some() || ["auto", "cover", "contain"].contains(&word)) {
                big.push(word);
            } else if is_place(word) {
                place.push(word);
            } else if let Some(found) = picture(word, pictures) {
                ground.picture = Some(found);
            } else if word != "scroll" {
                ground.color = Some(color_of(word)?);
            }
        }
        if !place.is_empty() {
            ground.position = Some(position(&place)?);
        }
        if behind {
            ground.size = Some(picture_size(&big)?);
        }
        Some(ground)
    }
}

/// `color` over `under`.
fn laid(color: Color, under: Color) -> Color {
    let alpha = color[3] + under[3] * (1. - color[3]);
    if alpha <= 0. {
        return color;
    }
    let channel = |at: usize| (color[at] * color[3] + under[at] * under[3] * (1. - color[3])) / alpha;
    [channel(0), channel(1), channel(2), alpha]
}

fn picture(text: &str, pictures: &mut BTreeMap<u64, String>) -> Option<Picture> {
    if text.eq_ignore_ascii_case("none") {
        return Some(Picture::None);
    }
    if text == THEME_URL {
        return Some(Picture::Number(THEME_PICTURE));
    }
    let (function, inside) = text.strip_suffix(')')?.split_once('(')?;
    if function.eq_ignore_ascii_case("url") {
        let url = inside.trim().trim_matches(['"', '\'']);
        url.starts_with("data:").then_some(())?;
        let mut hasher = DefaultHasher::new();
        url.hash(&mut hasher);
        // The low numbers are the app's own.
        let id = hasher.finish() | 1 << 63;
        pictures.insert(id, url.into());
        return Some(Picture::Number(id));
    }
    if !function.eq_ignore_ascii_case("linear-gradient") {
        return None;
    }
    let parts = color::split(inside);
    let (angle, stops) = match angle(parts.first()?.trim()) {
        Some(angle) => (angle, &parts[1..]),
        None => (180., &parts[..]),
    };
    // The engine has gradients of two colors.
    let [from, to] = stops else { return None };
    let stop = |text: &str, at: f32| {
        let (color, share) = color::share(text.trim());
        Some((color_of(color)?, share.unwrap_or(at)))
    };
    Some(Picture::Gradient(angle, [stop(from, 0.)?, stop(to, 1.)?]))
}

fn angle(text: &str) -> Option<f32> {
    let text = text.to_ascii_lowercase();
    if let Some(degrees) = text.strip_suffix("deg") {
        return degrees.parse::<f32>().ok().filter(|degrees| degrees.is_finite()).map(|degrees| degrees.rem_euclid(360.));
    }
    let sides = text.strip_prefix("to ")?;
    Some(match sides.trim() {
        "top" => 0.,
        "top right" | "right top" => 45.,
        "right" => 90.,
        "bottom right" | "right bottom" => 135.,
        "bottom" => 180.,
        "bottom left" | "left bottom" => 225.,
        "left" => 270.,
        "top left" | "left top" => 315.,
        _ => return None,
    })
}

fn repeat(word: &str) -> Option<(bool, bool)> {
    match word {
        "repeat" => Some((true, true)),
        "no-repeat" => Some((false, false)),
        "repeat-x" => Some((true, false)),
        "repeat-y" => Some((false, true)),
        _ => None,
    }
}

fn is_place(word: &str) -> bool {
    word == "0" || share(word).is_some() || ["left", "right", "top", "bottom", "center"].contains(&word)
}

fn position(words: &[&str]) -> Option<(f32, f32)> {
    let across = |word: &str| match word {
        "left" | "0" => Some(0.),
        "center" => Some(0.5),
        "right" => Some(1.),
        _ => share(word),
    };
    let down = |word: &str| match word {
        "top" | "0" => Some(0.),
        "center" => Some(0.5),
        "bottom" => Some(1.),
        _ => share(word),
    };
    match words {
        [one] => across(one).map(|x| (x, 0.5)).or_else(|| down(one).map(|y| (0.5, y))),
        [one, two] => across(one).zip(down(two)).or_else(|| across(two).zip(down(one))),
        _ => None,
    }
}

fn picture_size(words: &[&str]) -> Option<PictureSize> {
    match words {
        ["auto"] | ["auto", "auto"] => Some(PictureSize::Natural),
        ["cover"] => Some(PictureSize::Cover),
        ["contain"] => Some(PictureSize::Contain),
        [across, down] => Some(PictureSize::Shares(share(across)?.clamp(0., 10.), share(down)?.clamp(0., 10.))),
        _ => None,
    }
}

#[derive(Default)]
struct Draft {
    style: StyleRefinement,
    ground: Ground,
}

impl Draft {
    /// Takes over a declaration; None when it has no style here, or its value is none for it.
    fn declare(&mut self, name: &str, value: &str, families: &dyn Fn(&str) -> Vec<String>, pictures: &mut BTreeMap<u64, String>) -> Option<()> {
        let style = &mut self.style;
        match name {
            "color" => style.text.color = Some(color::hsla(color_of(value)?)),
            "background" => self.ground = Ground::read(value, pictures)?,
            "background-color" => self.ground.color = Some(color_of(value)?),
            "background-image" => self.ground.picture = Some(picture(value, pictures)?),
            "background-size" => self.ground.size = Some(picture_size(&words(value))?),
            "background-position" => self.ground.position = Some(position(&words(value))?),
            "background-repeat" => self.ground.repeat = Some(repeat(value)?),
            "opacity" => {
                let opacity = share(value).or_else(|| value.parse().ok()).filter(|opacity| opacity.is_finite())?;
                style.opacity = Some(opacity.clamp(0., 1.));
            }
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
                let (wide, line, ink) = drawn_line(value)?;
                let widths = &mut style.border_widths;
                for (side, slot) in [("border-top", &mut widths.top), ("border-right", &mut widths.right), ("border-bottom", &mut widths.bottom), ("border-left", &mut widths.left)] {
                    if name == "border" || name == side {
                        *slot = Some(wide);
                    }
                }
                if let Line::Drawn(line) = line {
                    style.border_style = Some(line);
                    // The color of the text, where a line names none.
                    style.border_color = ink.map(color::hsla).or(style.text.color).or(style.border_color);
                }
            }
            "border-color" => style.border_color = Some(color::hsla(color_of(value)?)),
            "border-style" => match line(value)? {
                Line::Drawn(line) => style.border_style = Some(line),
                Line::None => {
                    let widths = &mut style.border_widths;
                    (widths.top, widths.right, widths.bottom, widths.left) = (Some(px(0.).into()), Some(px(0.).into()), Some(px(0.).into()), Some(px(0.).into()));
                }
            },
            "border-width" => {
                let [top, right, bottom, left] = around(value, width)?;
                let widths = &mut style.border_widths;
                (widths.top, widths.right, widths.bottom, widths.left) = (Some(top), Some(right), Some(bottom), Some(left));
            }
            "border-top-width" => style.border_widths.top = Some(width(value)?),
            "border-right-width" => style.border_widths.right = Some(width(value)?),
            "border-bottom-width" => style.border_widths.bottom = Some(width(value)?),
            "border-left-width" => style.border_widths.left = Some(width(value)?),
            "border-radius" => {
                let [top_left, top_right, bottom_right, bottom_left] = around(value, |word| size(word, CORNER))?;
                let radii = &mut style.corner_radii;
                (radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left) = (Some(top_left), Some(top_right), Some(bottom_right), Some(bottom_left));
            }
            "border-top-left-radius" => style.corner_radii.top_left = Some(size(value, CORNER)?),
            "border-top-right-radius" => style.corner_radii.top_right = Some(size(value, CORNER)?),
            "border-bottom-right-radius" => style.corner_radii.bottom_right = Some(size(value, CORNER)?),
            "border-bottom-left-radius" => style.corner_radii.bottom_left = Some(size(value, CORNER)?),
            "outline" => {
                let (wide, line, ink) = drawn_line(value)?;
                let outline = style.outline.get_or_insert_default();
                outline.width = pixels(wide);
                outline.dashed = matches!(line, Line::Drawn(BorderStyle::Dashed));
                outline.color = ink.map(color::hsla).or(style.text.color).unwrap_or(outline.color);
            }
            "outline-color" => style.outline.get_or_insert_default().color = color::hsla(color_of(value)?),
            "outline-width" => style.outline.get_or_insert_default().width = pixels(width(value)?),
            "outline-style" => {
                let line = line(value)?;
                let outline: &mut ElementOutline = style.outline.get_or_insert_default();
                match line {
                    Line::Drawn(line) => outline.dashed = matches!(line, BorderStyle::Dashed),
                    Line::None => outline.width = px(0.),
                }
            }
            "outline-offset" => {
                let (sign, text) = value.strip_prefix('-').map_or((1., value), |text| (-1., text));
                style.outline.get_or_insert_default().offset = pixels(size(text, LINE)?) * sign;
            }
            "font" => {
                let words = words(value);
                let big = words.iter().position(|word| size(word, 1000.).is_some() && word.parse::<f32>().is_err())?;
                for word in &words[..big] {
                    self.declare("font-weight", word, families, pictures).or_else(|| self.declare("font-style", word, families, pictures))?;
                }
                self.declare("font-size", words[big], families, pictures)?;
                let mut rest = &words[big + 1..];
                if let ["/", line, after @ ..] = rest {
                    self.declare("line-height", line, families, pictures)?;
                    rest = after;
                }
                self.declare("font-family", &rest.join(" "), families, pictures)?;
            }
            "font-family" => {
                let known = families(value);
                // As in a browser: a list with nothing this device has leaves the font as it is.
                if let Some((first, more)) = known.split_first() {
                    style.text.font_family = Some(first.clone().into());
                    style.text.font_fallbacks = (!more.is_empty()).then(|| FontFallbacks::from_fonts(more.to_vec()));
                }
                (!value.is_empty()).then_some(())?;
            }
            "font-size" => style.text.font_size = Some(px(pixels(size(value, 40.)?).as_f32().max(6.)).into()),
            "font-weight" => {
                style.text.font_weight = Some(FontWeight(match value {
                    "normal" => 400.,
                    "bold" => 700.,
                    _ => value.parse::<f32>().ok().filter(|weight| (1. ..=1000.).contains(weight))?,
                }))
            }
            "font-style" => {
                style.text.font_style = Some(match value {
                    "normal" => FontStyle::Normal,
                    "italic" => FontStyle::Italic,
                    "oblique" => FontStyle::Oblique,
                    _ => return None,
                })
            }
            "line-height" => {
                let line: DefiniteLength = match value.parse::<f32>().ok().or_else(|| share(value)) {
                    Some(times) => relative(times.clamp(0.8, 3.)),
                    None => px(pixels(size(value, 100.)?).as_f32().max(8.)).into(),
                };
                style.text.line_height = Some(line);
            }
            _ => return None,
        }
        Some(())
    }
}

fn pixels(length: AbsoluteLength) -> gpui_kit::Pixels {
    match length {
        AbsoluteLength::Pixels(pixels) => pixels,
        AbsoluteLength::Rems(rems) => px(rems.0 * 16.),
    }
}

/// One to four values, as CSS goes around a box.
fn around(value: &str, read: impl Fn(&str) -> Option<AbsoluteLength>) -> Option<[AbsoluteLength; 4]> {
    let found = words(value).into_iter().map(read).collect::<Option<Vec<_>>>()?;
    match found[..] {
        [all] => Some([all; 4]),
        [one, two] => Some([one, two, one, two]),
        [one, two, three] => Some([one, two, three, two]),
        [one, two, three, four] => Some([one, two, three, four]),
        _ => None,
    }
}

/// The text a variable has for the rules of elements, with the picture of the theme over what the CSS sets.
pub fn theme_picture(shown: bool, name: &str) -> Option<String> {
    (shown && name == THEME_VARIABLE).then(|| THEME_URL.into())
}

#[cfg(test)]
mod tests {
    use super::super::{Page, applied};
    use super::*;
    use gpui_kit::Hsla;

    fn dressed(css: &str) -> Dressed {
        let page = Page { dark: true, attributes: [("data-theme", "dark".to_string())].into(), ..Page::default() };
        let found = applied(css, &page);
        let variables = found.variables.clone();
        dress(&found.elements, &|name| theme_picture(true, name).or_else(|| variables.get(name).cloned()), &|list| list.split(',').map(|name| name.trim().trim_matches('"').to_string()).collect())
    }

    fn ink(text: &str) -> Hsla {
        color::hsla(color_of(text).unwrap())
    }

    fn style(css: &str) -> StyleRefinement {
        let found = dressed(&format!(".chat-body {{ {css} }}"));
        assert_eq!(found.skipped, [], "{css}");
        found.elements.get(&Hook::Chat).cloned().unwrap_or_default().style
    }

    fn unread(css: &str) -> Vec<String> {
        dressed(css).skipped.into_iter().map(|(_, text)| text).collect()
    }

    #[test]
    fn colors_lines_corners_and_letters_become_a_style() {
        let found = style("color: var(--c, red); background: #102030; border: 2px dashed blue; border-radius: 4px 8px; opacity: 50%");
        assert_eq!((found.text.color, found.background.clone()), (Some(ink("red")), Some(Fill::from(ink("#102030")))));
        assert_eq!((found.border_widths.left, found.border_style, found.border_color), (Some(px(2.).into()), Some(BorderStyle::Dashed), Some(ink("blue"))));
        assert_eq!((found.corner_radii.top_left, found.corner_radii.top_right, found.opacity), (Some(px(4.).into()), Some(px(8.).into()), Some(0.5)));
        let found = style("outline: 3px solid rgb(1 2 3 / 50%); outline-offset: -2px; font: italic bold 15px/1.5 \"Iowan Old Style\", Georgia");
        assert_eq!(found.outline, Some(ElementOutline { width: px(3.), offset: px(-2.), color: ink("rgb(1 2 3 / 50%)"), dashed: false }));
        assert_eq!((found.text.font_family.as_deref(), found.text.font_weight, found.text.font_style), (Some("Iowan Old Style"), Some(FontWeight(700.)), Some(FontStyle::Italic)));
        assert_eq!((found.text.font_size, found.text.line_height), (Some(px(15.).into()), Some(relative(1.5))));
        assert_eq!(style("border: none").border_widths.top, Some(px(0.).into()));
        assert_eq!(style("outline: 0").outline.unwrap().width, px(0.));
        // Nothing grows past what an interface can bear.
        assert_eq!(style("font-size: 900px").text.font_size, Some(px(40.).into()));
        assert_eq!(style("border-width: 900px").border_widths.top, Some(px(LINE).into()));
    }

    #[test]
    fn a_background_has_a_picture_or_a_gradient_over_its_color() {
        let found = style("background: var(--theme-background-image) center / cover no-repeat red");
        assert_eq!(found.picture, Some(BackgroundPicture { id: THEME_PICTURE, size: PictureSize::Cover, position: (0.5, 0.5), repeat: (false, false) }));
        assert_eq!(found.background, Some(Fill::from(ink("red"))));
        let found = style("background: linear-gradient(to right, red, rgb(0 0 255 / 0%) 80%) black");
        assert_eq!(found.background, Some(linear_gradient(90., linear_color_stop(ink("red"), 0.), linear_color_stop(ink("black"), 0.8)).into()));
        let found = dressed(".chat-body{background-image:url('data:image/png;base64,AAAA');background-size:50% 100%}");
        let picture = found.elements[&Hook::Chat].style.picture.unwrap();
        assert_eq!((picture.size, found.pictures.get(&picture.id).map(String::as_str)), (PictureSize::Shares(0.5, 1.), Some("data:image/png;base64,AAAA")));
        assert_eq!(style("background: none").picture, Some(BackgroundPicture::default()));
    }

    #[test]
    fn the_cascade_and_important_decide() {
        let css = ".chat-body{color:red;opacity:.5} :root[data-theme=dark] .chat-body{color:blue} .chat-body{color:green}";
        assert_eq!(dressed(css).elements[&Hook::Chat].style.text.color, Some(ink("blue")));
        let found = dressed("[data-slot=\"button\"]{outline:3px solid red!important;color:red} button[data-slot=button]{background:red}");
        let rules = &found.elements[&Hook::Button];
        assert_eq!((rules.over.outline.unwrap().width, rules.over.text.color, rules.style.text.color), (px(3.), None, Some(ink("red"))));
        assert!(rules.style.background.is_some());
        let found = dressed(".chat-body{background:red} @media print{.chat-body{color:red}} :root[data-theme=light] .chat-body{opacity:0}");
        let rules = &found.elements[&Hook::Chat];
        assert_eq!((rules.style.text.color, rules.style.opacity), (None, None));
    }

    #[test]
    fn what_has_no_style_here_is_named_in_the_order_of_the_text() {
        let css = ".chat-body{display:none;color:red} .card{color:red} .chat-body:hover{color:red} .chat-body .x{color:red} \
                   :root[data-theme=light] .composer-wrap{margin:0;--x:1} .chat-body{color:nonsense;border-radius:50%} .chat-body{* {color:red} &{color:blue}} .chat-body, .y{opacity:1}";
        let expected = [
            ".chat-body: display",
            ".card",
            ".chat-body:hover",
            ".chat-body .x",
            ":root[data-theme=light] .composer-wrap: margin",
            ":root[data-theme=light] .composer-wrap: --x",
            ".chat-body: color",
            ".chat-body: border-radius",
            "*",
            ".y",
        ];
        let page = Page { dark: true, attributes: [("data-theme", "dark".to_string())].into(), ..Page::default() };
        let found = applied(css, &page);
        assert_eq!(found.skipped(&dress(&found.elements, &|_| None, &|_| Vec::new())), expected);
        assert_eq!(unread(".chat-body{background:radial-gradient(red,blue);border-image:none}"), [".chat-body: background", ".chat-body: border-image"]);
    }

    #[test]
    fn each_element_the_theme_guide_names_is_one_of_the_app_s() {
        for (selector, _) in ade_host::themes::HOOKS {
            assert_eq!(applied(&format!("{selector}{{color:red}}"), &Page::default()).elements.len(), 1, "{selector}");
        }
    }

    #[test]
    fn variables_that_never_end_are_no_value() {
        assert_eq!(unread(":root{--a:var(--b);--b:var(--a)} .chat-body{color:var(--a)}"), [".chat-body: color"]);
        assert_eq!(unread(".chat-body{color:var(--nothing)}"), [".chat-body: color"]);
        let chain: String = (0..30).map(|at| format!("--v{at}:var(--v{0}) var(--v{0});", at + 1)).collect();
        assert_eq!(unread(&format!(":root{{{chain}--v30:;}} .chat-body{{color:var(--v0)}}")), [".chat-body: color"]);
    }
}
