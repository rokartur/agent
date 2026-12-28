//! CSS colors as Chromium computes them, for the interface's own tokens and for the themes people bring: names, hex,
//! `rgb()`, `hsl()`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, `color-mix()`, and `var()`. What lies outside sRGB
//! is clipped.

use gpui_kit::{Hsla, Rgba};

/// Red, green, blue and alpha, not premultiplied, 0 to 1.
pub type Color = [f32; 4];

pub fn hsla(color: Color) -> Hsla {
    let [r, g, b, a] = color.map(|channel| channel.clamp(0., 1.));
    Rgba { r, g, b, a }.into()
}

pub fn of(color: Hsla) -> Color {
    let Rgba { r, g, b, a } = color.into();
    [r, g, b, a]
}

/// `#rrggbbaa`, as kit themes write colors.
pub fn hex(color: Color) -> String {
    let [r, g, b, a] = color.map(|channel| (channel.clamp(0., 1.) * 255.).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn linear(channel: f32) -> f32 {
    if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
}

fn encoded(channel: f32) -> f32 {
    if channel <= 0.0031308 { channel * 12.92 } else { 1.055 * channel.powf(1. / 2.4) - 0.055 }
}

fn to_oklab([r, g, b, alpha]: Color) -> Color {
    let [r, g, b] = [r, g, b].map(linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s, alpha]
}

fn from_oklab([lightness, a, b, alpha]: Color) -> Color {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let red = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
    let green = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
    let blue = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;
    let [r, g, b] = [red, green, blue].map(|channel| encoded(channel).clamp(0., 1.));
    [r, g, b, alpha]
}

/// `color-mix`, with `share` of `a` and the rest of `b`, weighted by alpha as CSS does.
fn mixed(a: Color, b: Color, share: f32) -> Color {
    let alpha = a[3] * share + b[3] * (1. - share);
    if alpha <= 0. {
        return [0.; 4];
    }
    let channel = |index: usize| (a[index] * a[3] * share + b[index] * b[3] * (1. - share)) / alpha;
    [channel(0), channel(1), channel(2), alpha]
}

/// `color-mix(in oklab, a share, b)`.
pub fn mix(a: Hsla, share: f32, b: Hsla) -> Hsla {
    hsla(from_oklab(mixed(to_oklab(of(a)), to_oklab(of(b)), share)))
}

/// `color-mix(in srgb, a share, b)`.
pub fn mix_srgb(a: Hsla, share: f32, b: Hsla) -> Hsla {
    hsla(mixed(of(a), of(b), share))
}

/// `color-mix(in srgb, color share, transparent)`, and Tailwind's `/share`.
pub fn fade(color: Hsla, share: f32) -> Hsla {
    Hsla { a: color.a * share, ..color }
}

/// `text` as a color; `variable` gives the text of a `var()`. None for what is no color.
pub fn parse(text: &str, variable: &dyn Fn(&str) -> Option<String>) -> Option<Color> {
    parse_at(text, variable, 0)
}

fn parse_at(text: &str, variable: &dyn Fn(&str) -> Option<String>, depth: usize) -> Option<Color> {
    // Two variables that name each other end here, as CSS makes both invalid.
    if depth > 16 {
        return None;
    }
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex(hex);
    }
    let Some((function, arguments)) = text.strip_suffix(')').and_then(|text| text.split_once('(')) else { return named(text) };
    match function.trim().to_ascii_lowercase().as_str() {
        "var" => {
            let parts = split(arguments);
            let name = parts.first()?.trim();
            let value = variable(name).and_then(|value| parse_at(&value, variable, depth + 1));
            value.or_else(|| parse_at(&parts.get(1..)?.join(","), variable, depth + 1))
        }
        "color-mix" => {
            let parts = split(arguments);
            let [space, first, second] = parts.as_slice() else { return None };
            let (first, one) = share(first);
            let (second, two) = share(second);
            let (one, two) = match (one, two) {
                (None, None) => (0.5, 0.5),
                (Some(one), None) => (one, 1. - one),
                (None, Some(two)) => (1. - two, two),
                (Some(one), Some(two)) => (one, two),
            };
            let sum = one + two;
            if sum <= 0. {
                return None;
            }
            let (first, second) = (parse_at(first, variable, depth + 1)?, parse_at(second, variable, depth + 1)?);
            let mut color = mix_in(space, first, second, one / sum)?;
            color[3] *= sum.min(1.);
            Some(color)
        }
        "rgb" | "rgba" => {
            let (values, alpha) = channels(arguments)?;
            let [r, g, b] = [0, 1, 2].map(|index| number(values[index], 255.).map(|value| (value / 255.).clamp(0., 1.)));
            Some([r?, g?, b?, alpha])
        }
        "hsl" | "hsla" => {
            let (values, alpha) = channels(arguments)?;
            Some(from_hsl([angle(values[0])?, number(values[1], 100.)? / 100., number(values[2], 100.)? / 100., alpha]))
        }
        "hwb" => {
            let (values, alpha) = channels(arguments)?;
            Some(from_hwb([angle(values[0])?, number(values[1], 100.)? / 100., number(values[2], 100.)? / 100., alpha]))
        }
        "lab" => {
            let (values, alpha) = channels(arguments)?;
            Some(from_lab([number(values[0], 100.)?, number(values[1], 125.)?, number(values[2], 125.)?, alpha]))
        }
        "lch" => {
            let (values, alpha) = channels(arguments)?;
            Some(from_lab(rectangular([number(values[0], 100.)?, number(values[1], 150.)?, angle(values[2])?, alpha])))
        }
        "oklch" if arguments.trim_start().starts_with("from ") => {
            let words = words(arguments);
            let [_, origin, lightness, chroma, hue] = words.as_slice() else { return None };
            let [l, c, h, alpha] = polar(to_oklab(parse_at(origin, variable, depth + 1)?));
            let of = |word: &str| relative(word, &[("l", l), ("c", c), ("h", h)]);
            Some(from_oklab(rectangular([of(lightness)?, of(chroma)?, of(hue)?, alpha])))
        }
        "oklch" => {
            let (values, alpha) = channels(arguments)?;
            Some(from_oklab(rectangular([number(values[0], 1.)?, number(values[1], 0.4)?, angle(values[2])?, alpha])))
        }
        "oklab" => {
            let (values, alpha) = channels(arguments)?;
            Some(from_oklab([number(values[0], 1.)?, number(values[1], 0.4)?, number(values[2], 0.4)?, alpha]))
        }
        _ => None,
    }
}

/// The arguments of a function, at the commas outside its inner functions.
pub fn split(text: &str) -> Vec<&str> {
    let (mut parts, mut depth, mut from) = (Vec::new(), 0usize, 0);
    for (at, letter) in text.char_indices() {
        match letter {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[from..]);
    parts
}

/// The arguments of a function that has them apart with spaces, those of its inner functions whole.
fn words(text: &str) -> Vec<&str> {
    let mut depth = 0usize;
    let apart = |letter: char| {
        match letter {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && letter.is_whitespace()
    };
    text.split(apart).filter(|word| !word.is_empty()).collect()
}

/// A channel of a color made `from` another: one of that color's, a number, or the least or the most of a few.
fn relative(word: &str, origin: &[(&str, f32)]) -> Option<f32> {
    if let Some((_, value)) = origin.iter().find(|(name, _)| *name == word.trim()) {
        return Some(*value);
    }
    let Some((function, arguments)) = word.trim().strip_suffix(')').and_then(|word| word.split_once('(')) else { return word.trim().parse().ok() };
    let values = split(arguments).into_iter().map(|word| relative(word, origin)).collect::<Option<Vec<f32>>>()?;
    match (function, values.as_slice()) {
        ("min", values) => values.iter().copied().reduce(f32::min),
        ("max", values) => values.iter().copied().reduce(f32::max),
        ("clamp", [least, value, most]) => Some(value.min(*most).max(*least)),
        _ => None,
    }
}

/// A color of `color-mix` and its percentage, written before or after it.
pub fn share(text: &str) -> (&str, Option<f32>) {
    let text = text.trim();
    let percent = |word: &str| word.strip_suffix('%')?.parse::<f32>().ok().map(|value| (value / 100.).clamp(0., 1.));
    if let Some((color, word)) = text.rsplit_once(char::is_whitespace)
        && let Some(value) = percent(word)
    {
        return (color, Some(value));
    }
    if let Some((word, color)) = text.split_once(char::is_whitespace)
        && let Some(value) = percent(word)
    {
        return (color, Some(value));
    }
    (text, None)
}

/// Three channels and the alpha, with commas or with spaces and a slash.
fn channels(text: &str) -> Option<([&str; 3], f32)> {
    let words: Vec<&str> = text.split([',', '/', ' ', '\t', '\n']).filter(|word| !word.is_empty()).collect();
    let alpha = match words.as_slice() {
        [_, _, _] => 1.,
        [_, _, _, alpha] => number(alpha, 1.)?.clamp(0., 1.),
        _ => return None,
    };
    Some(([words[0], words[1], words[2]], alpha))
}

/// A number, or a percentage of `whole`.
fn number(word: &str, whole: f32) -> Option<f32> {
    match word.strip_suffix('%') {
        _ if word == "none" => Some(0.),
        Some(percent) => Some(percent.parse::<f32>().ok()? / 100. * whole),
        None => word.parse().ok(),
    }
}

fn parse_hex(digits: &str) -> Option<Color> {
    if !digits.is_ascii() {
        return None;
    }
    let wide: String = match digits.len() {
        3 | 4 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        6 | 8 => digits.into(),
        _ => return None,
    };
    let channel = |index: usize| match wide.get(index * 2..index * 2 + 2) {
        Some(pair) => u8::from_str_radix(pair, 16).ok().map(|value| f32::from(value) / 255.),
        None => Some(1.),
    };
    Some([channel(0)?, channel(1)?, channel(2)?, channel(3)?])
}

/// An angle in degrees.
fn angle(word: &str) -> Option<f32> {
    let units = [("deg", 1.), ("grad", 0.9), ("rad", 180. / std::f32::consts::PI), ("turn", 360.)];
    let (digits, unit) = units.into_iter().find_map(|(name, unit)| Some((word.strip_suffix(name)?, unit))).unwrap_or((word, 1.));
    if word == "none" { Some(0.) } else { digits.parse::<f32>().ok().map(|value| (value * unit).rem_euclid(360.)) }
}

/// Lightness, chroma and hue as lightness and the two axes.
fn rectangular([lightness, chroma, hue, alpha]: Color) -> Color {
    let hue = hue.to_radians();
    [lightness, chroma * hue.cos(), chroma * hue.sin(), alpha]
}

fn polar([lightness, a, b, alpha]: Color) -> Color {
    [lightness, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.), alpha]
}

fn from_hsl([hue, saturation, lightness, alpha]: Color) -> Color {
    let channel = |offset: f32| {
        let k = (offset + hue / 30.) % 12.;
        lightness - saturation * lightness.min(1. - lightness) * (k - 3.).min(9. - k).clamp(-1., 1.)
    };
    [channel(0.), channel(8.), channel(4.), alpha]
}

fn to_hsl([r, g, b, alpha]: Color) -> Color {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (lightness, range) = ((most + least) / 2., most - least);
    if range == 0. {
        return [0., 0., lightness, alpha];
    }
    let hue = if most == r {
        ((g - b) / range).rem_euclid(6.)
    } else if most == g {
        (b - r) / range + 2.
    } else {
        (r - g) / range + 4.
    };
    [hue * 60., range / (1. - (2. * lightness - 1.).abs()), lightness, alpha]
}

fn from_hwb([hue, white, black, alpha]: Color) -> Color {
    if white + black >= 1. {
        let grey = white / (white + black);
        return [grey, grey, grey, alpha];
    }
    let [r, g, b, _] = from_hsl([hue, 1., 0.5, 1.]);
    let channel = |value: f32| value * (1. - white - black) + white;
    [channel(r), channel(g), channel(b), alpha]
}

fn to_hwb(color @ [r, g, b, alpha]: Color) -> Color {
    [to_hsl(color)[0], r.min(g).min(b), 1. - r.max(g).max(b), alpha]
}

/// The white of D50, which CSS measures `lab()` against.
const WHITE: [f32; 3] = [0.964_295_7, 1., 0.825_104_6];

fn from_lab([lightness, a, b, alpha]: Color) -> Color {
    let y = (lightness + 16.) / 116.;
    let part = |f: f32| if f.powi(3) > 216. / 24389. { f.powi(3) } else { (116. * f - 16.) / (24389. / 27.) };
    let [x, y, z] = [part(y + a / 500.) * WHITE[0], part(y), part(y - b / 200.) * WHITE[2]];
    // XYZ at D50 to linear sRGB, with Bradford's adaptation to D65 in the matrix.
    let red = 3.134_136 * x - 1.617_386 * y - 0.490_662_2 * z;
    let green = -0.978_795_5 * x + 1.916_254 * y + 0.033_442_73 * z;
    let blue = 0.071_955_4 * x - 0.228_976_8 * y + 1.405_386 * z;
    let [r, g, b] = [red, green, blue].map(|channel| encoded(channel).clamp(0., 1.));
    [r, g, b, alpha]
}

fn to_lab([r, g, b, alpha]: Color) -> Color {
    let [r, g, b] = [r, g, b].map(linear);
    let x = 0.436_065_7 * r + 0.385_151_5 * g + 0.143_078_4 * b;
    let y = 0.222_493_2 * r + 0.716_887 * g + 0.060_619_8 * b;
    let z = 0.013_923_9 * r + 0.097_076_2 * g + 0.714_100_4 * b;
    let part = |t: f32| if t > 216. / 24389. { t.cbrt() } else { (24389. / 27. * t + 16.) / 116. };
    let [x, y, z] = [part(x / WHITE[0]), part(y / WHITE[1]), part(z / WHITE[2])];
    [116. * y - 16., 500. * (x - y), 200. * (y - z), alpha]
}

/// `color-mix`'s first argument, as `in oklch longer hue`, applied to two colors.
/// shortcut: the wide RGB spaces and XYZ are missing; add them once a theme mixes in one.
fn mix_in(space: &str, a: Color, b: Color, share: f32) -> Option<Color> {
    let mut words = space.split_whitespace();
    let ("in", name, turn) = (words.next()?, words.next()?, words.next().unwrap_or("shorter")) else { return None };
    let round = |into: fn(Color) -> Color, out: fn(Color) -> Color, hue: usize| {
        let (mut first, mut second) = (into(a), into(b));
        // A grey has no hue, and takes the other's.
        let grey = |[r, g, b, _]: Color| (r - g).abs().max((g - b).abs()) < 1e-3;
        match (grey(a), grey(b)) {
            (true, false) => first[hue] = second[hue],
            (false, true) => second[hue] = first[hue],
            _ => {}
        }
        out(mixed_hue(first, second, share, hue, turn))
    };
    Some(match name.to_ascii_lowercase().as_str() {
        "srgb" => mixed(a, b, share),
        "srgb-linear" => {
            let light = |[r, g, b, alpha]: Color| [linear(r), linear(g), linear(b), alpha];
            let [r, g, b, alpha] = mixed(light(a), light(b), share);
            [encoded(r), encoded(g), encoded(b), alpha]
        }
        "oklab" => from_oklab(mixed(to_oklab(a), to_oklab(b), share)),
        "lab" => from_lab(mixed(to_lab(a), to_lab(b), share)),
        "oklch" => round(|color| polar(to_oklab(color)), |color| from_oklab(rectangular(color)), 2),
        "lch" => round(|color| polar(to_lab(color)), |color| from_lab(rectangular(color)), 2),
        "hsl" => round(to_hsl, from_hsl, 0),
        "hwb" => round(to_hwb, from_hwb, 0),
        _ => return None,
    })
}

/// `mixed` for a space with a hue at `at`: a hue goes round, and has no alpha in it.
fn mixed_hue(a: Color, b: Color, share: f32, at: usize, turn: &str) -> Color {
    let gap = b[at] - a[at];
    let gap = match turn {
        "longer" if gap > 0. && gap < 180. => gap - 360.,
        "longer" if gap > -180. && gap <= 0. => gap + 360.,
        "increasing" if gap < 0. => gap + 360.,
        "decreasing" if gap > 0. => gap - 360.,
        "shorter" if gap > 180. => gap - 360.,
        "shorter" if gap < -180. => gap + 360.,
        _ => gap,
    };
    let hue = (a[at] + gap * (1. - share)).rem_euclid(360.);
    let mut color = mixed(a, b, share);
    color[at] = hue;
    color
}

fn named(name: &str) -> Option<Color> {
    let name = name.to_ascii_lowercase();
    if name == "transparent" {
        return Some([0.; 4]);
    }
    let at = NAMES.binary_search_by_key(&name.as_str(), |(name, _)| name).ok()?;
    let [_, r, g, b] = NAMES[at].1.to_be_bytes().map(|channel| f32::from(channel) / 255.);
    Some([r, g, b, 1.])
}

/// Whether CSS has a color of this name, in lower case.
pub fn is_name(name: &str) -> bool {
    named(name).is_some()
}

#[rustfmt::skip]
const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4), ("azure", 0xf0ffff), ("beige", 0xf5f5dc), ("bisque", 0xffe4c4), ("black", 0x000000),
    ("blanchedalmond", 0xffebcd), ("blue", 0x0000ff), ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a), ("burlywood", 0xdeb887), ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e), ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc), ("crimson", 0xdc143c), ("cyan", 0x00ffff), ("darkblue", 0x00008b), ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9), ("darkgreen", 0x006400), ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b), ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc), ("darkred", 0x8b0000), ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f), ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f), ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3), ("deeppink", 0xff1493), ("deepskyblue", 0x00bfff), ("dimgray", 0x696969), ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0), ("forestgreen", 0x228b22), ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc), ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700), ("goldenrod", 0xdaa520), ("gray", 0x808080), ("green", 0x008000), ("greenyellow", 0xadff2f), ("grey", 0x808080), ("honeydew", 0xf0fff0), ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c), ("indigo", 0x4b0082), ("ivory", 0xfffff0), ("khaki", 0xf0e68c), ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5), ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6), ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2), ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3), ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a), ("lightseagreen", 0x20b2aa), ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899), ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0), ("lime", 0x00ff00), ("limegreen", 0x32cd32), ("linen", 0xfaf0e6), ("magenta", 0xff00ff),
    ("maroon", 0x800000), ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3), ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc), ("mediumvioletred", 0xc71585), ("midnightblue", 0x191970), ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1), ("moccasin", 0xffe4b5), ("navajowhite", 0xffdead), ("navy", 0x000080), ("oldlace", 0xfdf5e6), ("olive", 0x808000), ("olivedrab", 0x6b8e23), ("orange", 0xffa500),
    ("orangered", 0xff4500), ("orchid", 0xda70d6), ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98), ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093), ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("pink", 0xffc0cb), ("plum", 0xdda0dd), ("powderblue", 0xb0e0e6), ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1), ("saddlebrown", 0x8b4513), ("salmon", 0xfa8072), ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57), ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d), ("silver", 0xc0c0c0), ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd), ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xfffafa), ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4), ("tan", 0xd2b48c), ("teal", 0x008080), ("thistle", 0xd8bfd8), ("tomato", 0xff6347), ("turquoise", 0x40e0d0), ("violet", 0xee82ee), ("wheat", 0xf5deb3),
    ("white", 0xffffff), ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00), ("yellowgreen", 0x9acd32),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> String {
        let variable = |name: &str| match name {
            "--ink" => Some("oklch(0.97 0 0)".to_string()),
            "--loop" => Some("var(--loop)".into()),
            _ => None,
        };
        parse(text, &variable).map(hex).unwrap_or_default()
    }

    /// The expected values are Chromium's: a canvas filled with the color and read back.
    #[test]
    fn colors_come_out_as_chromium_paints_them() {
        for (text, expected) in [
            ("#abc", "#aabbccff"),
            ("rgb(255 255 255 / 8%)", "#ffffff14"),
            ("rgba(1, 2, 3, 0.5)", "#01020380"),
            ("hsl(210 50% 40%)", "#336699ff"),
            ("oklch(0.97 0 0)", "#f5f5f5ff"),
            ("oklch(0.552 0.016 285.938)", "#71717bff"),
            ("oklch(0.269 0 0)", "#262626ff"),
            ("color-mix(in srgb, white 50%, black)", "#808080ff"),
            ("color-mix(in srgb, var(--ink) 7%, transparent)", "#f5f5f512"),
            ("color-mix(in oklab, #ff0000 25%, transparent)", "#ff000040"),
            ("var(--none, #010203)", "#010203ff"),
            ("rebeccapurple", "#663399ff"),
            ("hwb(200 20% 40%)", "#337799ff"),
            ("lab(50% 40 20)", "#b95857ff"),
            ("lch(50% 30 200)", "#1d8487ff"),
            ("hsl(0.5turn 50% 40%)", "#339999ff"),
            ("color-mix(in hsl, red, lime)", "#ffff00ff"),
            ("color-mix(in hsl longer hue, red, lime)", "#0000ffff"),
            ("color-mix(in lab, white, black)", "#777777ff"),
            ("color-mix(in oklch, white, black)", "#636363ff"),
            ("var(--loop)", ""),
            ("color-mix(in srgb, white 20%, black 20%)", "#80808066"),
            ("blurple", ""),
        ] {
            assert_eq!(read(text), expected, "{text}");
        }
    }
}
