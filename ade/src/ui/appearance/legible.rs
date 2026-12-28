//! Keeps a palette readable (`appearance-model.ts`, legibility). A palette comes from a stranger: `foreground` in the
//! color of the background would blank every approval and question the app shows. So what the interface writes with is
//! measured against what it is written on, and what could not be read there is changed until it can.

use std::collections::BTreeMap;

use super::model::GLASS;

/// A color in sRGB: red, green, blue and alpha, each from 0 to 1.
pub type Rgba = [f64; 4];
type Rgb = [f64; 3];

/// The least contrast, as WCAG 2 counts it, of the interface's quiet text and of its red: the level of large text.
pub const LEGIBLE: f64 = 3.;
/// The least of body text, and of the label on an accent the theme names: level AA. It is also what anything found
/// under its own least is brought to.
pub const TEXT: f64 = 4.5;

const WINDOW: &str = "--background";
const RAISED: &str = "--surface-raised";
/// What the interface is painted on. The window's own background comes first: it is under the other three.
const GROUNDS: [&str; 4] = [WINDOW, "--surface", RAISED, "--surface-muted"];
const BODY: &str = "--foreground";
/// What it writes with on any of them: its text, and the red of a button that deletes.
const INKS: [&str; 4] = [BODY, "--text-secondary", "--text-muted", "--danger"];
const BUTTON: &str = "--accent";
const LABEL: &str = "--accent-foreground";
/// A ground that became the window's.
const AS_WINDOW: &str = "var(--background)";

const BLACK: Rgb = [0.; 3];
const WHITE: Rgb = [1.; 3];
const GREY: Rgb = [118. / 255.; 3];
/// Black, white, and the grey that reads on both, for grounds one dark and one light.
const POLES: [Rgb; 3] = [BLACK, WHITE, GREY];
/// How finely a color is moved towards a pole.
const STEPS: u32 = 64;
/// The least of the raised ground that the glass setting leaves in a menu, a dialog or the composer.
const LEAST_GLASS: f64 = GLASS.0 as f64 / 100.;
/// In how many steps glass is measured from its most to its least: two colors mixed can be darker than either.
const GRAIN: u32 = 16;

pub fn luminance(color: Rgb) -> f64 {
    let [r, g, b] = color.map(|channel| if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// `top` painted over `under`, which lets nothing through.
fn over([r, g, b, alpha]: Rgba, under: Rgb) -> Rgb {
    [r * alpha + under[0] * (1. - alpha), g * alpha + under[1] * (1. - alpha), b * alpha + under[2] * (1. - alpha)]
}

fn between(from: Rgb, to: Rgb, part: f64) -> Rgb {
    [0, 1, 2].map(|index| from[index] + (to[index] - from[index]) * part)
}

fn bare([r, g, b, _]: Rgba) -> Rgb {
    [r, g, b]
}

/// The contrast of two colors by how light each is.
pub fn ratio(a: f64, b: f64) -> f64 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn solid([r, g, b]: Rgb) -> Rgba {
    [r, g, b, 1.]
}

fn byte(channel: f64) -> u8 {
    (channel * 255. + 0.5).floor().clamp(0., 255.) as u8
}

/// `color` as a screen shows it: eight bits a channel.
fn shown(color: Rgb) -> Rgb {
    color.map(|channel| f64::from(byte(channel)) / 255.)
}

fn hex(color: Rgb) -> String {
    let [r, g, b] = color.map(byte);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Something text is written on, as the colors it can be and how light each is. Most grounds are one color. Glass is a
/// run of them, the raised ground with more and more of the page through it.
struct Ground(Vec<(Rgb, f64)>);

impl Ground {
    fn new(colors: impl IntoIterator<Item = Rgb>) -> Ground {
        Ground(colors.into_iter().map(|color| (color, luminance(color))).collect())
    }

    fn run(from: Rgb, to: Rgb) -> Ground {
        if from == to { Ground::new([from]) } else { Ground::new((0..=GRAIN).map(|step| between(from, to, f64::from(step) / f64::from(GRAIN)))) }
    }
}

/// The contrast of `ink` on the ground it reads worst on.
fn least(ink: Rgba, on: &[Ground]) -> f64 {
    // An ink that lets nothing through is the same color on every ground.
    let own = (ink[3] >= 1.).then(|| luminance(bare(ink)));
    let mut worst = f64::INFINITY;
    for Ground(colors) in on {
        let mut before = 0.;
        for (color, light) in colors {
            let gap = own.unwrap_or_else(|| luminance(over(ink, *color))) - light;
            // Lighter than the ground at one step and darker at the next: between them the ink is the ground.
            if gap == 0. || gap * before < 0. {
                return 1.;
            }
            before = gap;
            worst = worst.min(ratio(gap + light, *light));
        }
    }
    worst
}

/// Of black, white and grey, the one that reads best on all of `on`.
fn pole_for(on: &[Ground]) -> Rgb {
    let [mut best, rest @ ..] = POLES;
    for pole in rest {
        if least(solid(pole), on) > least(solid(best), on) {
            best = pole;
        }
    }
    best
}

/// Black or white, whichever reads better on `color`.
pub fn label_on([r, g, b, _]: crate::look::color::Color) -> String {
    hex(pole_for(&[Ground::new([[r, g, b].map(f64::from)])]))
}

/// The color to write with in place of `ink`, or None when `ink` has `floor` on all of `on`. A color that does not
/// keeps what it can of itself: it moves towards black, white or grey only until body text would read, so the muted
/// grey of a quiet theme stays a muted grey, and white on white ends as grey on white.
fn readable(ink: Rgba, on: &[Ground], floor: f64) -> Option<String> {
    if least(ink, on) >= floor {
        return None;
    }
    let pole = pole_for(on);
    let wanted = TEXT.min(least(solid(pole), on));
    let moved = (0..STEPS).map(|step| shown(between(bare(ink), pole, f64::from(step) / f64::from(STEPS))));
    Some(hex(moved.into_iter().find(|color| least(solid(*color), on) >= wanted).unwrap_or(pole)))
}

struct Grounds(Vec<(&'static str, Rgba)>);

impl Grounds {
    fn get(&self, token: &str) -> Option<Rgba> {
        self.0.iter().find(|(name, _)| *name == token).map(|(_, color)| *color)
    }

    fn window(&self) -> Rgba {
        self.get(WINDOW).unwrap_or(solid(WHITE))
    }

    /// What a window of `color` is painted as, with what is behind it when it lets that through.
    fn window_on(color: Rgba) -> Vec<Rgb> {
        if color[3] >= 1. { vec![over(color, BLACK)] } else { vec![over(color, BLACK), over(color, WHITE)] }
    }

    fn painted(&self) -> Vec<Ground> {
        let base = Grounds::window_on(self.window());
        let on = |under: &[Rgb], color: Rgba| under.iter().map(|below| over(color, *below)).collect::<Vec<_>>();
        let once: Vec<Rgb> = self.0.iter().flat_map(|(_, color)| on(&base, *color)).collect();
        let twice = self.0.iter().filter(|(_, color)| color[3] < 1.).flat_map(|(_, color)| on(&once, *color));
        let mut all: Vec<Ground> = base.iter().chain(&once).copied().chain(twice).map(|color| Ground::new([color])).collect();
        if let Some(raised @ [r, g, b, alpha]) = self.get(RAISED) {
            all.extend(base.iter().chain(&once).map(|below| Ground::run(over(raised, *below), over([r, g, b, alpha * LEAST_GLASS], *below))));
        }
        all
    }

    /// Body text has one color, so one color must do for body text on every ground.
    fn agreed(&self) -> bool {
        let on = self.painted();
        least(solid(pole_for(&on)), &on) >= TEXT
    }

    /// Gives the grounds `which` picks the color of the window.
    fn settle(&mut self, out: &mut BTreeMap<String, String>, which: impl Fn(Rgba) -> bool) {
        let window = self.window();
        for (token, color) in &mut self.0 {
            if *token != WINDOW && which(*color) {
                *color = window;
                out.insert(token.to_string(), AS_WINDOW.into());
            }
        }
    }
}

/// What to write over a palette so that text reads on everything it is written on: the variables to change, each with
/// its new value. `read` is the color a variable has, or None when it has none: nothing is said about that one, and
/// nothing at all without a window background, where no ground is known.
///
/// A ground is measured as everything it can be painted as. One that lets light through lies on the window, and on
/// each other ground on the window, as a tint lies on a sidebar. A window that lets light through is over black or
/// over white, because what is behind it is not known. And the raised ground is glass in a menu, a dialog and the
/// composer: anything from itself down to the least of it the glass setting leaves, over any of the others. Applied,
/// body text has at least `TEXT` on each of those and every other ink `LEGIBLE`.
///
/// The label of the accent button is measured on the accent. `own_accent` says the theme names that accent: its label
/// is then text of the theme's like any other, and held to `TEXT`. The system's accent under the app's own label is no
/// choice of the theme's (white on the blue macOS ships is 4 to 1), and is held to `LEGIBLE`.
pub fn overrides(read: impl Fn(&str) -> Option<Rgba>, own_accent: bool) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut grounds = Grounds(GROUNDS.into_iter().filter_map(|token| Some((token, read(token)?))).collect());
    let Some(window) = grounds.get(WINDOW) else { return out };

    // Grounds as far apart as black, grey and white leave no color that reads on all of them. Then the window keeps
    // its own, and a ground the window's text could not be read on becomes the window's.
    if !grounds.agreed() {
        let base = Grounds::window_on(window);
        let colors: Vec<Rgb> = base.iter().copied().chain(base.iter().map(|below| over(window, *below))).collect();
        let own: Vec<Ground> = colors.iter().map(|color| Ground::new([*color])).collect();
        let pole = solid(pole_for(&own));
        if least(pole, &own) >= TEXT {
            grounds.settle(&mut out, |color| {
                let here: Vec<Ground> = colors.iter().map(|below| Ground::new([over(color, *below)])).collect();
                least(pole, &here) < TEXT
            });
        }
    }
    // A tint can read on the window and not on the ground it is also laid on: then the grounds that let light through
    // become the window's too.
    if !grounds.agreed() {
        grounds.settle(&mut out, |color| color[3] < 1.);
    }
    // Two grounds text reads on can mix, in glass, to one it does not. A window that lets nothing through is then the
    // only ground there is.
    if !grounds.agreed() && window[3] >= 1. {
        grounds.settle(&mut out, |_| true);
    }
    // What is left is a window that lets through light its text cannot be read against: the plain page, black or white,
    // whichever the window is nearer to.
    if !grounds.agreed() {
        let plain = if luminance(bare(window)) < luminance(GREY) { BLACK } else { WHITE };
        for (token, color) in &mut grounds.0 {
            *color = solid(plain);
            out.insert(token.to_string(), hex(plain));
        }
    }

    let on = grounds.painted();
    for token in INKS {
        if let Some(fixed) = read(token).and_then(|ink| readable(ink, &on, if token == BODY { TEXT } else { LEGIBLE })) {
            out.insert(token.into(), fixed);
        }
    }
    if let (Some(button), Some(label)) = (read(BUTTON), read(LABEL)) {
        let floor = if own_accent { TEXT } else { LEGIBLE };
        let mut faces: Vec<Ground> = on.iter().map(|Ground(colors)| Ground::new(colors.iter().map(|(color, _)| over(button, *color)))).collect();
        if least(label, &faces) < floor {
            // An accent that lets through grounds its label cannot agree with is painted solid, as it is on the window.
            if least(solid(pole_for(&faces)), &faces) < floor {
                let face = shown(faces[0].0[0].0);
                faces = vec![Ground::new([face])];
                out.insert(BUTTON.into(), hex(face));
            }
            // A label has no shade to keep: it takes the color that reads best on the button.
            out.insert(LABEL.into(), hex(pole_for(&faces)));
        }
    }
    out
}

/// Grounds a theme's CSS alone can set, with body text on them: a row that is pressed or chosen, a control.
const MORE_GROUNDS: [&str; 7] = ["--surface-pressed", "--surface-thumb", "--control-surface", "--accent-subtle", "--control-on-subtle", "--details-surface", "--selection"];
/// And the inks: what says how something went, and code.
const MORE_INKS: [&str; 17] = [
    "--success",
    "--warning",
    "--info",
    "--window-heading",
    "--tone-teal",
    "--tone-sky",
    "--tone-orchid",
    "--tone-violet",
    "--tone-rose",
    "--tone-amber",
    "--tone-green",
    "--syntax-string",
    "--syntax-number",
    "--syntax-keyword",
    "--syntax-type",
    "--syntax-function",
    "--syntax-property",
];
/// What a control that is on is filled with, and the mark on it.
const FILLS: [&str; 2] = ["--control-on", "--control-fill"];
const MARK: &str = "--control-glyph";

/// What to write over the variables of a theme's CSS that no palette has, `set` of them, once `overrides` is written:
/// a ground body text cannot be read on becomes the window's, and an ink that cannot be read moves until it can.
pub fn stray_overrides(read: impl Fn(&str) -> Option<Rgba>, set: impl Fn(&str) -> bool) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let grounds = Grounds(GROUNDS.into_iter().filter_map(|token| Some((token, read(token)?))).collect());
    let (Some(_), Some(body)) = (grounds.get(WINDOW), read(BODY)) else { return out };
    let on = grounds.painted();
    let painted = |color: Rgba| on.iter().map(|Ground(colors)| Ground::new(colors.iter().map(|(under, _)| over(color, *under)))).collect::<Vec<_>>();
    for token in MORE_GROUNDS.into_iter().filter(|token| set(token)) {
        if read(token).is_some_and(|color| least(body, &painted(color)) < LEGIBLE) {
            out.insert(token.into(), AS_WINDOW.into());
        }
    }
    for token in MORE_INKS.into_iter().filter(|token| set(token)) {
        if let Some(fixed) = read(token).and_then(|ink| readable(ink, &on, LEGIBLE)) {
            out.insert(token.into(), fixed);
        }
    }
    if FILLS.into_iter().chain([MARK]).any(&set) {
        let fills: Vec<Ground> = FILLS.into_iter().filter_map(&read).flat_map(painted).collect();
        if read(MARK).is_some_and(|mark| least(mark, &fills) < LEGIBLE) {
            out.insert(MARK.into(), hex(pole_for(&fills)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    type Palette = BTreeMap<&'static str, Rgba>;

    fn color(text: &str) -> Rgba {
        let channel = |at: usize| f64::from(u8::from_str_radix(&text[at..at + 2], 16).unwrap()) / 255.;
        [channel(1), channel(3), channel(5), 1.]
    }

    fn clear(text: &str, alpha: f64) -> Rgba {
        let [r, g, b, _] = color(text);
        [r, g, b, alpha]
    }

    const TOKENS: [&str; 10] = [GROUNDS[0], GROUNDS[1], GROUNDS[2], GROUNDS[3], INKS[0], INKS[1], INKS[2], INKS[3], BUTTON, LABEL];

    fn palette(colors: [&str; 10]) -> Palette {
        TOKENS.into_iter().zip(colors.map(color)).collect()
    }

    /// The light palette the app shipped as this was measured: zinc on white.
    fn light() -> Palette {
        palette(["#ffffff", "#fafafa", "#ffffff", "#f4f4f5", "#18181b", "#52525c", "#71717b", "#e7000b", "#007aff", "#ffffff"])
    }

    fn dark() -> Palette {
        palette(["#09090b", "#18181b", "#27272a", "#27272a", "#fafafa", "#d4d4d8", "#9f9fa9", "#ff6467", "#0a84ff", "#ffffff"])
    }

    fn with(mut palette: Palette, patch: &[(&'static str, Rgba)]) -> Palette {
        palette.extend(patch.iter().copied());
        palette
    }

    fn fix(palette: &Palette, own_accent: bool) -> Vec<(String, String)> {
        overrides(|token| palette.get(token).copied(), own_accent).into_iter().collect()
    }

    fn fixed(palette: &Palette) -> Vec<(String, String)> {
        fix(palette, false)
    }

    fn want(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(token, value)| (token.to_string(), value.to_string())).collect()
    }

    /// `palette` with `out` written over it, as the windows would have it.
    fn applied(palette: &Palette, out: &[(String, String)]) -> Palette {
        let mut next = palette.clone();
        for (token, value) in out {
            let token = TOKENS.into_iter().find(|known| known == token).unwrap();
            next.insert(token, if value == AS_WINDOW { palette[WINDOW] } else { color(value) });
        }
        next
    }

    fn contrast(ink: Rgba, ground: Rgb) -> f64 {
        ratio(luminance(over(ink, ground)), luminance(ground))
    }

    /// Everything a ground of `palette` is painted as, written out again here: a test that asked the code under test
    /// would agree with anything it did. The glass is measured at thirteen settings of its slider, not at the code's.
    fn painted(palette: &Palette) -> Vec<Rgb> {
        let window = palette[WINDOW];
        let base = if window[3] >= 1. { vec![over(window, BLACK)] } else { vec![over(window, BLACK), over(window, WHITE)] };
        let all: Vec<Rgba> = GROUNDS.iter().filter_map(|token| palette.get(token).copied()).collect();
        let lay = |under: &[Rgb]| all.iter().flat_map(|color| under.iter().map(|below| over(*color, *below)).collect::<Vec<_>>()).collect::<Vec<_>>();
        let once = lay(&base);
        let twice = lay(&once);
        let mut out: Vec<Rgb> = base.iter().chain(&once).copied().collect();
        if let Some([r, g, b, alpha]) = palette.get(RAISED) {
            for below in out.clone() {
                out.extend((0..13).map(|step| over([*r, *g, *b, alpha * (0.4 + 0.6 * f64::from(step) / 12.)], below)));
            }
        }
        out.extend(twice);
        out
    }

    fn least_of(palette: &Palette, token: &str) -> f64 {
        let ink = palette[token];
        let on = painted(palette).into_iter().map(|ground| if token == LABEL { over(palette[BUTTON], ground) } else { ground });
        on.map(|ground| contrast(ink, ground)).fold(f64::INFINITY, f64::min)
    }

    /// Every text of `palette` that has less than it is held to; `slack` is a part of the floor.
    fn under(palette: &Palette, own_accent: bool, slack: f64) -> Vec<&'static str> {
        let floor = |token: &str| if token == BODY || (token == LABEL && own_accent) { TEXT } else { LEGIBLE };
        let there = |token: &&str| palette.contains_key(token) && (*token != LABEL || palette.contains_key(BUTTON));
        INKS.into_iter().chain([LABEL]).filter(there).filter(|token| least_of(palette, token) < floor(token) * (1. - slack)).collect()
    }

    #[test]
    fn a_palette_that_reads_is_left_as_it_is() {
        for palette in [light(), dark()] {
            assert_eq!(fixed(&palette), []);
            assert!(under(&palette, false, 0.).is_empty());
        }
        // The app's own quiet text and its red are under AA on its muted ground, and are the app's to keep.
        assert!(least_of(&light(), "--text-muted") < TEXT && least_of(&light(), "--danger") < TEXT);
    }

    #[test]
    fn body_text_is_held_to_aa_and_quiet_text_to_what_can_be_read() {
        // A grey at 3.5 to 1 on white.
        let grey = color("#8a8a8a");
        for token in ["--text-secondary", "--text-muted", "--danger"] {
            assert_eq!(fixed(&with(light(), &[(token, grey)])), []);
        }
        let palette = with(light(), &[(BODY, grey)]);
        let out = fixed(&palette);
        assert_eq!(out.len(), 1);
        let next = applied(&palette, &out);
        assert!(least_of(&next, BODY) >= TEXT);
        // Still a grey, and the lightest one that will do: a shade lighter is under AA on the muted ground.
        let [r, g, b, _] = next[BODY];
        assert!(r == g && g == b && r > 0.35);
        assert!(least_of(&with(light(), &[(BODY, [r + 4. / 255., g + 4. / 255., b + 4. / 255., 1.])]), BODY) < TEXT);
        assert_eq!(fixed(&next), []);
    }

    #[test]
    fn text_in_the_color_of_its_ground_is_moved_until_it_reads() {
        let two = |ink: &str, ground: &str| Palette::from([(BODY, color(ink)), (WINDOW, color(ground))]);
        assert_eq!(fixed(&two("#ffffff", "#ffffff")), want(&[(BODY, "#747474")]));
        assert_eq!(fixed(&two("#000000", "#000000")), want(&[(BODY, "#787878")]));
        for palette in [with(light(), &[(BODY, color("#ffffff"))]), with(dark(), &[(BODY, color("#09090b"))]), with(dark(), &[("--danger", color("#18181b"))])] {
            let out = fixed(&palette);
            assert_eq!(out.len(), 1);
            let next = applied(&palette, &out);
            assert!(least_of(&next, &out[0].0) >= TEXT && under(&next, false, 0.).is_empty());
        }
        // A dark and a light ground leave the grey that reads on both.
        let split = Palette::from([(WINDOW, color("#000000")), ("--surface", color("#ffffff")), (BODY, color("#ffffff"))]);
        assert_eq!(fixed(&split), want(&[(BODY, "#767676")]));
    }

    #[test]
    fn a_menu_is_glass() {
        // A menu over the light sidebar is a grey between them, and nothing reads on all three: the sidebar goes.
        assert_eq!(fixed(&with(dark(), &[("--surface", color("#fafafa"))])), want(&[("--surface", AS_WINDOW)]));
        let menu = |window: &str, raised: &str, ink: &str| Palette::from([(WINDOW, color(window)), (RAISED, color(raised)), (BODY, color(ink))]);
        assert_eq!(fixed(&menu("#000000", "#ffffff", "#767676")), want(&[(RAISED, AS_WINDOW)]));
        // Black reads on this red and on this green, and not on the brown they mix to.
        assert_eq!(fixed(&menu("#ff0000", "#00a000", "#000000")), want(&[(RAISED, AS_WINDOW)]));
    }

    #[test]
    fn text_that_nearly_reads_keeps_its_color() {
        // Solarized Dark writes its quiet text at 2.8 to 1.
        let solarized = Palette::from([(WINDOW, color("#002b36")), ("--surface", color("#073642")), (BODY, color("#93a1a1")), ("--text-muted", color("#586e75"))]);
        let out = fixed(&solarized);
        assert_eq!(out.len(), 1);
        let ([r, g, b, _], [was_r, was_g, was_b, _]) = (color(&out[0].1), color("#586e75"));
        assert!(r > was_r && g > was_g && b > was_b && r < g && g < b && b < 0.85);
    }

    #[test]
    fn see_through_text_and_grounds_are_measured_as_painted() {
        assert_eq!(fixed(&with(light(), &[(BODY, clear("#000000", 0.))])), want(&[(BODY, "#000000")]));
        assert_eq!(fixed(&with(dark(), &[(BODY, clear("#ffffff", 0.1))])), want(&[(BODY, "#ffffff")]));
        assert_eq!(fixed(&with(light(), &[(BODY, clear("#000000", 0.7))])), []);
        let tint = Palette::from([(WINDOW, color("#000000")), (RAISED, color("#555555")), ("--surface-muted", clear("#ffffff", 0.45)), (BODY, color("#ffffff"))]);
        assert_eq!(fixed(&tint), want(&[("--surface-muted", AS_WINDOW)]));
    }

    #[test]
    fn the_label_of_the_accent_button_takes_the_color_that_reads_best() {
        assert_eq!(fixed(&with(light(), &[(BUTTON, color("#ffd60a"))])), want(&[(LABEL, "#000000")]));
        assert_eq!(fixed(&with(light(), &[(LABEL, color("#007aff"))])), want(&[(LABEL, "#000000")]));
        assert_eq!(fixed(&with(dark(), &[(BUTTON, color("#1d2b53")), (LABEL, color("#1d2b53"))])), want(&[(LABEL, "#ffffff")]));
        // White on the blue macOS ships stays under the app's own label, and is held to AA once a theme names it.
        assert_eq!(fix(&light(), false), []);
        assert_eq!(fix(&light(), true), want(&[(LABEL, "#000000")]));
        let through = Palette::from([(WINDOW, color("#000000")), ("--surface", color("#ffffff")), (BODY, color("#767676")), (BUTTON, clear("#767676", 0.5)), (LABEL, color("#767676"))]);
        assert_eq!(fixed(&through), want(&[(BUTTON, "#3b3b3b"), (LABEL, "#ffffff")]));
    }

    #[test]
    fn a_window_text_cannot_be_read_against_becomes_the_plain_page() {
        for (window, plain) in [(clear("#767676", 0.5), "#ffffff"), (clear("#202020", 0.4), "#000000")] {
            let palette = with(dark(), &[(WINDOW, window), ("--surface", color("#ffffff"))]);
            let out = fixed(&palette);
            for token in GROUNDS {
                assert!(out.contains(&(token.into(), plain.into())), "{token}");
            }
            assert!(under(&applied(&palette, &out), false, 0.).is_empty());
        }
        // Without a window nothing is known of what anything is painted on.
        assert_eq!(fixed(&Palette::from([("--surface", color("#ffffff")), (BODY, color("#ffffff"))])), []);
    }

    #[test]
    fn whatever_the_palette_what_comes_out_can_be_read() {
        let mut seed: u32 = 0x2f6e2b1;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(seed) / 4294967296.
        };
        let (mut changed, mut conflicts) = (0, 0);
        for round in 0..1000 {
            let mut palette = Palette::new();
            for token in TOKENS {
                if random() <= 0.06 {
                    continue;
                }
                let pick = random();
                // Black, white and the grey between them come up often: palettes that hide text are built from them.
                let [r, g, b] = match pick {
                    _ if pick < 0.15 => BLACK,
                    _ if pick < 0.3 => WHITE,
                    _ if pick < 0.4 => GREY,
                    _ => shown([random(), random(), random()]),
                };
                let alpha = if random() < 0.33 { (random() * 100.).round() / 100. } else { 1. };
                palette.insert(token, [r, g, b, alpha]);
            }
            let own_accent = round % 2 == 0;
            let out = fix(&palette, own_accent);
            changed += usize::from(!out.is_empty());
            conflicts += usize::from(out.iter().any(|(token, _)| GROUNDS.contains(&token.as_str())));
            if !palette.contains_key(WINDOW) {
                assert_eq!(out, []);
                continue;
            }
            let next = applied(&palette, &out);
            // Glass is measured in steps, here and there, and not the same ones: they agree to the grain of a step.
            assert_eq!(under(&next, own_accent, 0.01), [] as [&str; 0], "{palette:?} {out:?}");
            assert_eq!(fix(&next, own_accent), [], "{palette:?} {out:?}");
        }
        assert!(changed > 750 && conflicts > 125);
    }
}
