//! The colors and the font of the terminals: what the user chose in the app, over their Ghostty config, over the app's
//! theme (`terminal-appearance.ts`).

use ade_core::ghostty::{GhosttyColors, GhosttyLook};
use gpui_kit::{App, Font, FontFallbacks, Global, Hsla, Pixels, Rgba, px};
use libghostty_vt::color::{Palette, PaletteIndex, Rgb};

use crate::look::{Choice, look};

/// xterm.js's own 16 colors, which a program's output had in the web interface.
const ANSI: [u32; 16] = [
    0x2e3436, 0xcc0000, 0x4e9a06, 0xc4a000, 0x3465a4, 0x75507b, 0x06989a, 0xd3d7cf, 0x555753, 0xef2929, 0x8ae234, 0xfce94f, 0x729fcf, 0xad7fa8, 0x34e2e2, 0xeeeeec,
];

/// The user's Ghostty config, read once when the app starts its first terminal.
struct Ghostty(Option<GhosttyLook>);

impl Global for Ghostty {}

/// Which parts the user chose in the app; their Ghostty config fills in the others.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Chosen {
    pub family: bool,
    pub size: bool,
    pub colors: bool,
}

impl Chosen {
    fn of(choice: &Choice, dark: bool) -> Chosen {
        let themed = if dark { &choice.darks } else { &choice.light };
        Chosen {
            family: !choice.mono.is_empty() || !choice.terminal.is_empty(),
            size: !choice.terminal.is_empty() || choice.terminal_size != Choice::default().terminal_size,
            colors: !themed.is_empty() || choice.high_contrast,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    /// The letter under the cursor.
    pub cursor_accent: Rgb,
    /// Over the terminal's background, so it has no transparency left.
    pub selection: Rgb,
    pub selection_foreground: Option<Rgb>,
    pub palette: [Rgb; 256],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Appearance {
    pub colors: Colors,
    pub font: Font,
    pub size: Pixels,
}

/// How a terminal looks now.
pub fn appearance(cx: &mut App) -> Appearance {
    if !cx.has_global::<Ghostty>() {
        // A picture of the interface must not depend on the computer it is taken on.
        let config = if cfg!(test) || std::env::var_os("ADE_NO_GHOSTTY").is_some() { None } else { ade_core::ghostty::load() };
        cx.set_global(Ghostty(config));
    }
    let (look, ghostty) = (look(cx), cx.global::<Ghostty>().0.as_ref());
    let chosen = Chosen::of(&look.choice, look.dark);
    let app = AppColors { background: rgb(look.background), foreground: rgb(look.foreground), selection: look.selection };
    let theirs = ghostty.filter(|_| !chosen.colors).map(|ghostty| if look.dark { &ghostty.dark } else { &ghostty.light });
    let (font, size) = font_over(look.terminal.clone(), look.choice.terminal_size, chosen, ghostty, cfg!(target_os = "macos"));
    Appearance { colors: colors_over(app, theirs), font, size: px(size) }
}

fn font_over(own: Font, size: f32, chosen: Chosen, ghostty: Option<&GhosttyLook>, mac: bool) -> (Font, f32) {
    let mut font = own;
    if let Some((first, rest)) = ghostty.filter(|_| !chosen.family).and_then(|ghostty| ghostty.font_family.split_first()) {
        let behind = font.fallbacks.as_ref().map(|fallbacks| fallbacks.fallback_list().to_vec()).unwrap_or_default();
        let families = rest.iter().cloned().chain([font.family.to_string()]).chain(behind).collect();
        (font.family, font.fallbacks) = (first.clone().into(), Some(FontFallbacks::from_fonts(families)));
    }
    // A point is a pixel on macOS and 4/3 of one elsewhere.
    let theirs = ghostty.filter(|_| !chosen.size).and_then(|ghostty| ghostty.font_size);
    (font, theirs.map_or(size, |points| points * if mac { 1. } else { 4. / 3. }))
}

#[derive(Clone, Copy)]
struct AppColors {
    background: Rgb,
    foreground: Rgb,
    selection: Hsla,
}

fn colors_over(app: AppColors, ghostty: Option<&GhosttyColors>) -> Colors {
    let of = |color: Option<&Option<String>>| color.and_then(Option::as_deref).and_then(|color| Rgb::parse(color).ok());
    let background = of(ghostty.map(|theirs| &theirs.background)).unwrap_or(app.background);
    let foreground = of(ghostty.map(|theirs| &theirs.foreground)).unwrap_or(app.foreground);
    let mut palette = palette();
    for (index, color) in ghostty.map(|theirs| &theirs.palette).into_iter().flatten() {
        if let Ok(color) = Rgb::parse(color) {
            palette[usize::from(*index)] = color;
        }
    }
    Colors {
        background,
        foreground,
        cursor: of(ghostty.map(|theirs| &theirs.cursor)).unwrap_or(foreground),
        cursor_accent: background,
        selection: of(ghostty.map(|theirs| &theirs.selection_background)).unwrap_or_else(|| blend(background, app.selection)),
        selection_foreground: of(ghostty.map(|theirs| &theirs.selection_foreground)),
        palette,
    }
}

/// The 256 colors of a terminal nobody themed.
fn palette() -> [Rgb; 256] {
    let mut palette = [Rgb::default(); 256];
    for (at, color) in palette.iter_mut().enumerate() {
        *color = match at {
            0..16 => Rgb { r: (ANSI[at] >> 16) as u8, g: (ANSI[at] >> 8) as u8, b: ANSI[at] as u8 },
            16..232 => {
                let level = |step: usize| if step == 0 { 0 } else { (step * 40 + 55) as u8 };
                let at = at - 16;
                Rgb { r: level(at / 36), g: level(at / 6 % 6), b: level(at % 6) }
            }
            _ => {
                let grey = (8 + (at - 232) * 10) as u8;
                Rgb { r: grey, g: grey, b: grey }
            }
        };
    }
    palette
}

impl Colors {
    pub fn to_palette(self) -> Palette {
        Palette(self.palette)
    }

    pub fn indexed(&self, index: PaletteIndex) -> Rgb {
        self.palette[usize::from(index.0)]
    }
}

pub fn rgb(color: Hsla) -> Rgb {
    let rgba = color.to_rgb();
    let byte = |part: f32| (part * 255.).round() as u8;
    Rgb { r: byte(rgba.r), g: byte(rgba.g), b: byte(rgba.b) }
}

pub fn hsla(rgb: Rgb) -> Hsla {
    Rgba { r: f32::from(rgb.r) / 255., g: f32::from(rgb.g) / 255., b: f32::from(rgb.b) / 255., a: 1. }.into()
}

/// `over` with its transparency on `ground`.
pub fn blend(ground: Rgb, over: Hsla) -> Rgb {
    let (top, alpha) = (rgb(Hsla { a: 1., ..over }), over.a);
    let part = |ground: u8, top: u8| (f32::from(ground) + (f32::from(top) - f32::from(ground)) * alpha).round() as u8;
    Rgb { r: part(ground.r, top.r), g: part(ground.g, top.g), b: part(ground.b, top.b) }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use gpui_kit::{black, font};

    use super::*;

    fn ghostty() -> GhosttyLook {
        let dark = GhosttyColors {
            background: Some("#101010".into()),
            foreground: Some("#eeeeee".into()),
            palette: BTreeMap::from([(1, "#cc0011".into()), (17, "#000011".into())]),
            ..Default::default()
        };
        GhosttyLook { light: GhosttyColors::default(), dark, font_family: vec!["Fira Code".into(), "Menlo".into()], font_size: Some(15.) }
    }

    fn hex(color: Rgb) -> String {
        format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
    }

    #[test]
    fn ghosttys_colors_go_over_the_apps_and_what_its_config_leaves_out_stays() {
        let app = AppColors { background: Rgb { r: 255, g: 255, b: 255 }, foreground: Rgb::default(), selection: Hsla { a: 0.2, ..black() } };
        let plain = colors_over(app, None);
        assert_eq!([plain.background, plain.foreground, plain.cursor, plain.cursor_accent, plain.selection].map(hex), ["#ffffff", "#000000", "#000000", "#ffffff", "#cccccc"]);
        assert_eq!([1, 16, 17, 21, 231, 232, 255].map(|at| hex(plain.palette[at])), ["#cc0000", "#000000", "#00005f", "#0000ff", "#ffffff", "#080808", "#eeeeee"]);
        let theirs = ghostty();
        assert_eq!(colors_over(app, Some(&theirs.light)), plain);
        let dark = colors_over(app, Some(&theirs.dark));
        assert_eq!([dark.background, dark.foreground, dark.cursor, dark.cursor_accent].map(hex), ["#101010", "#eeeeee", "#eeeeee", "#101010"]);
        assert_eq!([1, 2, 17].map(|at| hex(dark.palette[at])), ["#cc0011", "#4e9a06", "#000011"]);
    }

    #[test]
    fn a_font_size_or_theme_picked_in_the_app_wins_over_ghosttys() {
        let theirs = ghostty();
        let over = |choice: Choice, mac| {
            let chosen = Chosen::of(&choice, true);
            let own = font(choice.mono.first().cloned().unwrap_or("JetBrains Mono".into()));
            let (font, size) = font_over(own, choice.terminal_size, chosen, Some(&theirs), mac);
            (font.family.to_string(), size, chosen.colors)
        };
        assert_eq!(over(Choice::default(), true), ("Fira Code".into(), 15., false));
        assert_eq!(over(Choice::default(), false).1, 20.);
        assert_eq!(over(Choice { mono: vec!["Monaco".into()], ..Choice::default() }, true).0, "Monaco");
        assert_eq!(over(Choice { terminal_size: 16., ..Choice::default() }, true).1, 16.);
        let ocean = BTreeMap::from([("--background".to_string(), "#001122".to_string())]);
        assert!(over(Choice { darks: ocean.clone(), ..Choice::default() }, true).2);
        assert!(!over(Choice { light: ocean, ..Choice::default() }, true).2, "the other mode's theme says nothing about this one");
    }
}
