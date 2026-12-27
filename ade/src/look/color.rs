//! CSS colors as Chromium computes them, for the interface's own tokens and for the themes people bring: hex, `rgb()`,
//! `hsl()`, `oklch()`, `oklab()`, `color-mix()` in sRGB and OKLab, and `var()`. What lies outside sRGB is clipped.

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
            let mut color = match space.split_whitespace().nth(1)? {
                "srgb" => mixed(first, second, one / sum),
                "oklab" => from_oklab(mixed(to_oklab(first), to_oklab(second), one / sum)),
                _ => return None,
            };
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
            let hue = values[0].trim_end_matches("deg").parse::<f32>().ok()?.rem_euclid(360.);
            let (saturation, lightness) = (number(values[1], 100.)? / 100., number(values[2], 100.)? / 100.);
            let channel = |offset: f32| {
                let k = (offset + hue / 30.) % 12.;
                lightness - saturation * lightness.min(1. - lightness) * (k - 3.).min(9. - k).clamp(-1., 1.)
            };
            Some([channel(0.), channel(8.), channel(4.), alpha])
        }
        "oklch" => {
            let (values, alpha) = channels(arguments)?;
            let (lightness, chroma) = (number(values[0], 1.)?, number(values[1], 0.4)?);
            let hue = if values[2] == "none" { 0. } else { values[2].trim_end_matches("deg").parse::<f32>().ok()?.to_radians() };
            Some(from_oklab([lightness, chroma * hue.cos(), chroma * hue.sin(), alpha]))
        }
        "oklab" => {
            let (values, alpha) = channels(arguments)?;
            Some(from_oklab([number(values[0], 1.)?, number(values[1], 0.4)?, number(values[2], 0.4)?, alpha]))
        }
        _ => None,
    }
}

/// The arguments of a function, at the commas outside its inner functions.
fn split(text: &str) -> Vec<&str> {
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

/// A color of `color-mix` and its percentage, written before or after it.
fn share(text: &str) -> (&str, Option<f32>) {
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

/// shortcut: the names our own sheets and themes use; add the CSS list once a theme brings another.
fn named(name: &str) -> Option<Color> {
    Some(match name.to_ascii_lowercase().as_str() {
        "black" => [0., 0., 0., 1.],
        "white" => [1.; 4],
        "transparent" => [0.; 4],
        "red" => [1., 0., 0., 1.],
        _ => return None,
    })
}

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
            ("var(--loop)", ""),
            ("color-mix(in srgb, white 20%, black 20%)", "#80808066"),
            ("blurple", ""),
        ] {
            assert_eq!(read(text), expected, "{text}");
        }
    }
}
