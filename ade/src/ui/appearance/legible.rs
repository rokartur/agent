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
