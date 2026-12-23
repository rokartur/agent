//! How a terminal shows the house colors. They are picked for a dark background; every other theme derives its
//! colors from them when a frame goes out, per attached terminal, so one frame serves a dark and a light terminal.

use super::render::Color;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    /// Red and green moved to orange and blue, for red-green color blindness.
    DarkDaltonized,
    LightDaltonized,
    /// The 16 colors the Linux console and conhost show.
    Ansi,
    /// NO_COLOR: bold, underline and reverse only.
    NoColor,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Palette {
    pub theme: Theme,
    /// Without it 24-bit colors go out as their nearest of the 256.
    pub truecolor: bool,
}

/// The palette for a terminal: `setting` is the `theme` setting, `light` what the terminal said of its background,
/// `env` reads the terminal's environment.
pub fn palette(setting: &str, light: Option<bool>, env: impl Fn(&str) -> Option<String>) -> Palette {
    let theme = match setting {
        _ if env("NO_COLOR").is_some_and(|value| !value.is_empty()) => Theme::NoColor,
        "light" => Theme::Light,
        "dark-daltonized" => Theme::DarkDaltonized,
        "light-daltonized" => Theme::LightDaltonized,
        "ansi" => Theme::Ansi,
        "auto" if light == Some(true) => Theme::Light,
        _ => Theme::Dark,
    };
    // Windows Terminal speaks 24-bit color but sets no COLORTERM.
    let truecolor = env("COLORTERM").is_some_and(|value| value == "truecolor" || value == "24bit") || env("WT_SESSION").is_some();
    Palette { theme, truecolor }
}

/// The SGR parameters that draw `color` as text, or as the background with `background`; None leaves the terminal's own.
pub fn color_code(color: Color, background: bool, palette: Palette) -> Option<String> {
    let layer = if background { 48 } else { 38 };
    let (rgb, exact) = match color {
        _ if palette.theme == Theme::NoColor => return None,
        Color::Default => return None,
        // The terminal's own 16 colors already suit its background.
        Color::Ansi(n) if n < 16 => return Some(basic_code(n, background)),
        Color::Ansi(n) if palette.theme == Theme::Dark => return Some(format!("{layer};5;{n}")),
        Color::Ansi(n) => (ansi_rgb(n), false),
        Color::Rgb(rgb) => (rgb, false),
        Color::Exact(rgb) => (rgb, true),
    };
    let rgb = if exact { rgb } else { recolor(rgb, palette.theme) };
    if palette.theme == Theme::Ansi {
        return nearest_16(rgb, background).map(|n| basic_code(n, background));
    }
    Some(if palette.truecolor { format!("{layer};2;{};{};{}", rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff) } else { format!("{layer};5;{}", nearest_256(rgb)) })
}

/// `color_code` for what is behind a dialog. Text fades to half its distance from the theme's background, but not past
/// the faintest text the TUI draws (`DIM`), so it stays readable; a background always fades by half, so text stands
/// out on it as before. The terminal's own colors are mixed from the values xterm gives them.
pub fn dimmed_code(color: Color, background: bool, palette: Palette) -> Option<String> {
    const FAINTEST: f32 = 0x6e as f32;
    let light = matches!(palette.theme, Theme::Light | Theme::LightDaltonized);
    let rgb = match color {
        _ if palette.theme == Theme::NoColor => return None,
        // The 16 colors have one gray, the one DIM gets.
        _ if palette.theme == Theme::Ansi => return (!background).then(|| basic_code(8, false)),
        Color::Default if background => return None,
        Color::Default if light => 0,
        Color::Default => 0xffffff,
        Color::Ansi(n) if n < 16 => ansi_rgb(n),
        Color::Ansi(n) => recolor(ansi_rgb(n), palette.theme),
        Color::Rgb(rgb) => recolor(rgb, palette.theme),
        Color::Exact(rgb) => rgb,
    };
    // On a light theme colors count from white, so the same fade goes toward it.
    let flip = if light { 0xffffff } else { 0 };
    let channels = [16, 8, 0].map(|shift| ((rgb ^ flip) >> shift & 0xff) as f32);
    let brightness = 0.299 * channels[0] + 0.587 * channels[1] + 0.114 * channels[2];
    let keep = if background { 0.5 } else { (FAINTEST / brightness).clamp(0.5, 1.0) };
    let faded = channels.iter().fold(0, |rgb, channel| (rgb << 8) | (channel * keep).round() as u32) ^ flip;
    color_code(Color::Exact(faded), background, palette)
}

fn recolor(rgb: u32, theme: Theme) -> u32 {
    match theme {
        Theme::Light => mirror(rgb),
        Theme::DarkDaltonized => daltonize(rgb),
        Theme::LightDaltonized => mirror(daltonize(rgb)),
        Theme::Dark | Theme::Ansi | Theme::NoColor => rgb,
    }
}

/// SGR 30-37 and 90-97, 40-47 and 100-107: the Linux console reads no `38;5`.
fn basic_code(n: u8, background: bool) -> String {
    let base = match (background, n < 8) {
        (false, true) => 30,
        (false, false) => 90 - 8,
        (true, true) => 40,
        (true, false) => 100 - 8,
    };
    (base + u32::from(n)).to_string()
}

/// The same hue with its lightness turned over: light text for a dark background becomes dark text for a light one.
fn mirror(rgb: u32) -> u32 {
    let (hue, saturation, lightness) = hsl(rgb);
    from_hsl(hue, saturation, 1.0 - lightness)
}

/// Greens turn blue and reds orange, so added and removed, ok and error differ for red-green color blindness.
fn daltonize(rgb: u32) -> u32 {
    let (hue, saturation, lightness) = hsl(rgb);
    let hue = match hue {
        _ if saturation < 0.2 => return rgb,
        75.0..165.0 => 215.0,
        345.0.. | ..20.0 => 35.0,
        _ => return rgb,
    };
    from_hsl(hue, saturation, lightness)
}

/// The nearest of the 16 colors by hue, None for the terminal's own; backgrounds use only the first 8, which every
/// console draws.
fn nearest_16(rgb: u32, background: bool) -> Option<u8> {
    let (hue, saturation, lightness) = hsl(rgb);
    if saturation < 0.25 || !(0.12..=0.92).contains(&lightness) {
        return match (background, lightness) {
            (false, 0.7..) | (true, ..0.6) => None,
            (false, ..0.15) => Some(0),
            (false, _) => Some(8),
            (true, _) => Some(7),
        };
    }
    let base = match hue {
        30.0..75.0 => 3,
        75.0..165.0 => 2,
        165.0..200.0 => 6,
        200.0..265.0 => 4,
        265.0..330.0 => 5,
        _ => 1,
    };
    Some(if !background && lightness > 0.6 { base + 8 } else { base })
}

/// The nearest of the 6x6x6 cube and the 24 grays, the part of the 256 colors no terminal theme redefines.
fn nearest_256(rgb: u32) -> u8 {
    const LEVELS: [u32; 6] = [0, 95, 135, 175, 215, 255];
    let channels = [rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff];
    let level = |value: u32| (0..6).min_by_key(|&i| LEVELS[i].abs_diff(value)).expect("six levels");
    let [r, g, b] = channels.map(level);
    let cube = 16 + 36 * r + 6 * g + b;
    let gray_index = ((channels.iter().sum::<u32>() / 3).saturating_sub(3) / 10).min(23);
    let distance = |candidate: u32| -> u32 {
        let [cr, cg, cb] = [candidate >> 16, (candidate >> 8) & 0xff, candidate & 0xff];
        [cr.abs_diff(channels[0]), cg.abs_diff(channels[1]), cb.abs_diff(channels[2])].iter().map(|d| d * d).sum()
    };
    let gray = 232 + gray_index as u8;
    if distance(ansi_rgb(gray)) < distance(ansi_rgb(cube as u8)) { gray } else { cube as u8 }
}

/// xterm's RGB for 256-color index `n`.
fn ansi_rgb(n: u8) -> u32 {
    const BASIC: [u32; 16] = [0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5, 0x7f7f7f, 0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff];
    const LEVELS: [u32; 6] = [0, 95, 135, 175, 215, 255];
    match n {
        0..16 => BASIC[usize::from(n)],
        16..232 => {
            let i = u32::from(n - 16);
            (LEVELS[(i / 36) as usize] << 16) | (LEVELS[(i / 6 % 6) as usize] << 8) | LEVELS[(i % 6) as usize]
        }
        _ => 0x010101 * (8 + 10 * u32::from(n - 232)),
    }
}

/// Hue in degrees, saturation and lightness from 0 to 1.
fn hsl(rgb: u32) -> (f32, f32, f32) {
    let [r, g, b] = [rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff].map(|channel| channel as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (max + min) / 2.0;
    let chroma = max - min;
    if chroma == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let saturation = chroma / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if max == r {
        60.0 * ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / chroma + 2.0)
    } else {
        60.0 * ((r - g) / chroma + 4.0)
    };
    (hue, saturation, lightness)
}

fn from_hsl(hue: f32, saturation: f32, lightness: f32) -> u32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let x = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hue as u32 / 60 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let channel = |value: f32| ((value + lightness - chroma / 2.0).clamp(0.0, 1.0) * 255.0).round() as u32;
    (channel(r) << 16) | (channel(g) << 8) | channel(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIGHT: Palette = Palette { theme: Theme::Light, truecolor: true };

    #[test]
    fn dark_keeps_256_colors_and_quantizes_24_bit_without_truecolor() {
        let dark = Palette::default();
        assert_eq!(color_code(Color::Ansi(245), false, dark).as_deref(), Some("38;5;245"));
        assert_eq!(color_code(Color::Ansi(6), true, dark).as_deref(), Some("46"));
        assert_eq!(color_code(Color::Rgb(0xffffff), false, dark).as_deref(), Some("38;5;231"));
        assert_eq!(color_code(Color::Rgb(0x8a8a8a), false, dark).as_deref(), Some("38;5;245"));
        assert_eq!(color_code(Color::Rgb(0x58a6ff), false, Palette { truecolor: true, ..dark }).as_deref(), Some("38;2;88;166;255"));
    }

    #[test]
    fn light_turns_bright_text_dark_and_keeps_its_hue() {
        assert_eq!(color_code(Color::Ansi(255), false, LIGHT).as_deref(), Some("38;2;17;17;17"));
        assert_eq!(color_code(Color::Rgb(0xffffff), false, LIGHT).as_deref(), Some("38;2;0;0;0"));
        let (hue, _, lightness) = hsl(mirror(0x34d77b));
        assert!((hue - hsl(0x34d77b).0).abs() < 2.0 && lightness < 0.5, "{hue} {lightness}");
        assert_eq!(color_code(Color::Exact(0x123456), false, LIGHT).as_deref(), Some("38;2;18;52;86"), "a chosen syntax theme stays");
        assert_eq!(color_code(Color::Ansi(1), false, LIGHT).as_deref(), Some("31"));
    }

    #[test]
    fn daltonized_ok_and_error_are_blue_and_orange() {
        let blind = Palette { theme: Theme::DarkDaltonized, truecolor: true };
        let hue = |code: Option<String>| {
            let channels: Vec<u32> = code.unwrap().split(';').skip(2).map(|n| n.parse().unwrap()).collect();
            hsl((channels[0] << 16) | (channels[1] << 8) | channels[2]).0.round()
        };
        assert_eq!(hue(color_code(Color::Rgb(0x34d77b), false, blind)), 215.0);
        assert_eq!(hue(color_code(Color::Rgb(0xff5c57), false, blind)), 35.0);
        assert_eq!(hue(color_code(Color::Ansi(22), true, blind)), 215.0);
    }

    #[test]
    fn ansi_uses_the_16_colors_and_no_color_none() {
        let ansi = Palette { theme: Theme::Ansi, truecolor: true };
        assert_eq!(color_code(Color::Rgb(0xff5c57), false, ansi).as_deref(), Some("91"));
        assert_eq!(color_code(Color::Ansi(22), true, ansi).as_deref(), Some("42"));
        assert_eq!(color_code(Color::Ansi(245), false, ansi).as_deref(), Some("90"));
        assert_eq!(color_code(Color::Ansi(255), false, ansi), None);
        assert_eq!(color_code(Color::Ansi(237), true, ansi), None);
        let none = Palette { theme: Theme::NoColor, truecolor: true };
        assert_eq!(color_code(Color::Rgb(0xff5c57), false, none), None);
    }

    #[test]
    fn dimmed_text_fades_toward_the_background_and_stays_readable() {
        let rgb = |code: Option<String>| code.unwrap().split(';').skip(2).fold(0, |rgb, n| (rgb << 8) | n.parse::<u32>().unwrap());
        // WCAG's contrast ratio, from 1 to 21.
        let luminance = |rgb: u32| {
            let [r, g, b] = [rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff].map(|channel| (channel as f32 / 255.0).powf(2.2));
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let contrast = |a: u32, b: u32| (luminance(a).max(luminance(b)) + 0.05) / (luminance(a).min(luminance(b)) + 0.05);
        for (theme, screen) in [(Theme::Dark, 0x000000), (Theme::DarkDaltonized, 0x000000), (Theme::Light, 0xffffff), (Theme::LightDaltonized, 0xffffff)] {
            let palette = Palette { theme, truecolor: true };
            assert_eq!(rgb(dimmed_code(Color::Default, false, palette)), if screen == 0 { 0x808080 } else { 0x7f7f7f });
            assert_eq!(dimmed_code(Color::Default, true, palette), None);
            for color in [0xffffff, 0x9e9e9e, 0x6e6e6e, 0xff5c57, 0x34d77b, 0x58a6ff, 0xffd866].map(Color::Rgb) {
                let full = contrast(rgb(color_code(color, false, palette)), screen);
                let dimmed = contrast(rgb(dimmed_code(color, false, palette)), screen);
                assert!(dimmed <= full && dimmed > full.min(3.0) * 0.95, "{theme:?} {color:?} {full} {dimmed}");
            }
            let on_prompt = contrast(rgb(dimmed_code(Color::Default, false, palette)), rgb(dimmed_code(Color::Ansi(237), true, palette)));
            assert!(on_prompt >= 3.0, "{theme:?} {on_prompt}");
        }
    }

    #[test]
    fn dimming_keeps_to_the_colors_a_terminal_has() {
        let dark = Palette::default();
        assert_eq!(dimmed_code(Color::Ansi(255), false, dark).as_deref(), Some("38;5;243"));
        assert_eq!(dimmed_code(Color::Ansi(237), true, dark).as_deref(), Some("48;5;234"));
        assert_eq!(dimmed_code(Color::Exact(0xffffff), true, dark).as_deref(), Some("48;5;244"));
        let ansi = Palette { theme: Theme::Ansi, truecolor: true };
        assert_eq!(dimmed_code(Color::Rgb(0xff5c57), false, ansi).as_deref(), Some("90"));
        assert_eq!(dimmed_code(Color::Ansi(22), true, ansi), None);
        assert_eq!(dimmed_code(Color::Rgb(0xff5c57), false, Palette { theme: Theme::NoColor, truecolor: true }), None);
    }

    #[test]
    fn auto_follows_the_background_and_no_color_wins() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |name: &str| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_string());
        assert_eq!(palette("auto", Some(true), env(&[])).theme, Theme::Light);
        assert_eq!(palette("auto", None, env(&[])).theme, Theme::Dark);
        assert_eq!(palette("light", Some(false), env(&[("COLORTERM", "truecolor")])), Palette { theme: Theme::Light, truecolor: true });
        assert_eq!(palette("ansi", None, env(&[("NO_COLOR", "1")])).theme, Theme::NoColor);
        assert!(palette("dark", None, env(&[("WT_SESSION", "x")])).truecolor);
    }
}
