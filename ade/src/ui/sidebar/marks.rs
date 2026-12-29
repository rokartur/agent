//! The small signs of the list: a status, a project's mark, an agent's, the turning ring and the fold's chevron
//! (`sidebar-row.tsx`, `sidebar.css`).

use std::f32::consts::TAU;
use std::time::Duration;

use ade_core::sidebar::Status;
use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, App, Div, ElementId, FontWeight, Hsla, PathBuilder, Role, SharedString, Stateful, canvas, div, img, point, px, relative};

use super::identity;
use crate::i18n::tr;
use crate::look::{color, fade, look, mono_family, radius, text};
use crate::ui::icons::{brand, has_brand, icon};
use crate::ui::kit::motion::{self, Turning};
use crate::ui::kit::tooltip;

fn css(text: &str) -> Hsla {
    color::hsla(color::parse(text, &|_| None).unwrap_or_default())
}

/// The colors that only the sidebar has: `--sb-*`.
#[derive(Clone, Copy)]
pub struct Tones {
    pub hover: Hsla,
    pub active: Hsla,
    pub picked: Hsla,
    /// Around the open and the picked rows.
    pub edge: Hsla,
    pub draft: Hsla,
    pub draft_over: Hsla,
    pub label: Hsla,
    /// Around what a drag would land on.
    pub target: Hsla,
}

impl Tones {
    /// In a group that is tinted with `color`.
    pub fn of_group(self, color: Hsla) -> Tones {
        Tones { hover: fade(color, 0.14), picked: fade(color, 0.2), active: fade(color, 0.28), ..self }
    }
}

/// The ground of a group that is tinted with `color`.
pub fn group_tint(color: Hsla) -> Hsla {
    fade(color, 0.12)
}

pub fn tones(cx: &App) -> Tones {
    let look = look(cx);
    let (over, white) = (|share| fade(look.foreground, share), gpui_kit::white());
    let target = fade(look.system_accent, 0.7);
    let (draft, draft_over) = (fade(look.warning, 0.04), fade(look.warning, 0.08));
    if look.dark {
        Tones { hover: over(0.08), active: over(0.11), picked: over(0.07), edge: gpui_kit::transparent_black(), draft, draft_over, label: css("#8f8f8f"), target }
    } else {
        Tones { hover: css("oklch(99.2% 0 0)"), active: white, picked: white, edge: fade(look.border, 0.7), draft, draft_over, label: look.text_muted, target }
    }
}

pub fn status_label(status: Status) -> &'static str {
    match status {
        Status::NeedsYou => "Needs you",
        Status::Failed => "Failed",
        Status::Done => "Done",
        Status::Working => "Working",
        Status::Waiting => "Waiting",
        Status::Starting => "Starting",
        Status::Idle => "Idle",
        Status::Asleep => "Asleep",
    }
}

/// The status as it is stored, which the end to end tests know a glyph by.
fn status_name(status: Status) -> &'static str {
    match status {
        Status::NeedsYou => "needs_you",
        Status::Failed => "failed",
        Status::Done => "done",
        Status::Working => "working",
        Status::Waiting => "waiting",
        Status::Starting => "starting",
        Status::Idle => "idle",
        Status::Asleep => "asleep",
    }
}

/// A box of 14 px for a sign that a screen reader names.
pub fn sign(name: SharedString) -> Stateful<Div> {
    div().id(ElementId::Name(name.clone())).role(Role::Image).aria_label(name).flex().flex_none().items_center().justify_center().size(px(14.))
}

/// One icon per status, the same in a row, a card and the bell. The web had dots of 7 px, which only their colors told
/// apart.
pub fn status_glyph(status: Status, cx: &App) -> Stateful<Div> {
    let look = look(cx);
    let (name, color) = match status {
        Status::Working => ("", look.text_muted),
        Status::Starting => ("loader", look.foreground),
        Status::NeedsYou => ("circle-question-mark", look.warning),
        Status::Done => ("circle-check", look.foreground),
        Status::Failed => ("circle-x", look.danger),
        Status::Waiting => ("bell", look.text_muted),
        Status::Idle => ("message-circle", look.text_muted),
        Status::Asleep => ("moon", look.text_muted),
    };
    let glyph = if status == Status::Working { turning(cx) } else { icon(name, 14.).into_any_element() };
    sign(tr(status_label(status), cx)).data("class", "sb-glyph").data("status", status_name(status)).text_color(color).child(glyph)
}

/// `.sb-spinner`: a ring of 12 px whose top side is dark, 800 ms a turn.
fn turning(cx: &App) -> AnyElement {
    let look = look(cx);
    let (track, head) = (fade(look.text_secondary, 0.4), look.foreground);
    let ring = move |turn: f32| {
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let (center, radius) = (bounds.center(), 5.25);
                let at = |angle: f32| center + point(px(radius * angle.cos()), px(radius * angle.sin()));
                // The top side of a border is the quarter around its middle.
                let start = TAU * (turn - 0.375);
                for (from, long, color) in [(start + TAU / 4., true, track), (start, false, head)] {
                    let to = from + if long { TAU * 0.75 } else { TAU / 4. };
                    let mut arc = PathBuilder::stroke(px(1.5));
                    arc.move_to(at(from));
                    arc.arc_to(point(px(radius), px(radius)), px(0.), long, true, at(to));
                    if let Ok(arc) = arc.build() {
                        window.paint_path(arc, color);
                    }
                }
            },
        )
        .size_full()
    };
    let spot = div().id("spinner").data("class", "sb-spinner").size(px(12.));
    if cx.reduce_motion() {
        return spot.child(ring(0.)).into_any_element();
    }
    spot.with_animation("turning", Animation::new(Duration::from_millis(800)).repeat(), move |spot, turn| spot.child(ring(turn))).into_any_element()
}

/// The chevron of what folds: down while it is open, turned to the right while it is folded.
pub fn chevron(id: impl Into<ElementId>, open: bool, size: f32) -> Turning {
    Turning::new(id, icon("chevron-down", size), if open { 0. } else { -0.25 }).lasts(Duration::from_millis(150), motion::EASE)
}

/// Light and dark, 600 and 400 of Tailwind's colors, in the order of `identity::COLORS`.
const PROJECT_COLORS: [(&str, &str); 18] = [
    ("oklch(44.6% 0.03 256.802)", "oklch(70.7% 0.022 261.325)"),
    ("oklch(57.7% 0.245 27.325)", "oklch(70.4% 0.191 22.216)"),
    ("oklch(64.6% 0.222 41.116)", "oklch(75% 0.183 55.934)"),
    ("oklch(66.6% 0.179 58.318)", "oklch(82.8% 0.189 84.429)"),
    ("oklch(68.1% 0.162 75.834)", "oklch(85.2% 0.199 91.936)"),
    ("oklch(64.8% 0.2 131.684)", "oklch(84.1% 0.238 128.85)"),
    ("oklch(62.7% 0.194 149.214)", "oklch(79.2% 0.209 151.711)"),
    ("oklch(59.6% 0.145 163.225)", "oklch(76.5% 0.177 163.223)"),
    ("oklch(60% 0.118 184.704)", "oklch(77.7% 0.152 181.912)"),
    ("oklch(60.9% 0.126 221.723)", "oklch(78.9% 0.154 211.53)"),
    ("oklch(58.8% 0.158 241.966)", "oklch(74.6% 0.16 232.661)"),
    ("oklch(54.6% 0.245 262.881)", "oklch(70.7% 0.165 254.624)"),
    ("oklch(51.1% 0.262 276.966)", "oklch(67.3% 0.182 276.935)"),
    ("oklch(54.1% 0.281 293.009)", "oklch(70.2% 0.183 293.541)"),
    ("oklch(55.8% 0.288 302.321)", "oklch(71.4% 0.203 305.504)"),
    ("oklch(59.1% 0.293 322.896)", "oklch(74% 0.238 322.16)"),
    ("oklch(59.2% 0.249 0.584)", "oklch(71.8% 0.202 349.761)"),
    ("oklch(58.6% 0.253 17.585)", "oklch(71.2% 0.194 13.428)"),
];

fn palette(at: usize, cx: &App) -> Hsla {
    let (light, dark) = PROJECT_COLORS[at];
    css(if look(cx).dark { dark } else { light })
}

/// Whether a group's color is one of the user's own, `#rrggbb`.
pub fn is_custom_color(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|digits| digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
}

/// A thread group's color: a name of `identity::COLORS`, or the user's own.
pub fn group_color(color: &str, cx: &App) -> Option<Hsla> {
    if is_custom_color(color) {
        return Some(css(color));
    }
    identity::COLORS.iter().position(|name| *name == color).map(|at| palette(at, cx))
}

/// The icons of the interface a project can have as its own, stored as `iconly:<name>`.
pub const PROJECT_GLYPHS: [&str; 13] = ["folder", "bot", "bookmark", "camera", "cpu", "github", "globe", "heart", "layers", "palette", "pencil", "star", "zap"];

/// The icons a thread group can have, by category, stored as a project's are.
pub const GROUP_GLYPHS: [(&str, &[&str]); 6] = [
    ("Work", &["target", "flag", "calendar", "presentation", "chart-pie", "users", "user", "message-circle", "inbox", "send", "bell", "graduation-cap"]),
    (
        "Code",
        &[
            "code-xml",
            "square-terminal",
            "bot",
            "git-branch",
            "git-pull-request",
            "git-merge",
            "git-fork",
            "github",
            "database",
            "hard-drive",
            "cpu",
            "network",
            "blocks",
            "variable",
            "plug",
            "flask-conical",
        ],
    ),
    ("Files", &["folder", "folder-open", "file", "file-text", "file-code", "file-spreadsheet", "archive", "package", "layers", "book-open", "bookmark", "paperclip"]),
    ("Status", &["circle-check", "circle-dot", "circle-alert", "triangle-alert", "clock", "eye", "lock", "activity", "gauge", "zap", "flame", "star", "heart", "thumbs-up"]),
    (
        "Objects",
        &[
            "rocket",
            "lightbulb",
            "wand-sparkles",
            "palette",
            "camera",
            "clapperboard",
            "mic",
            "wrench",
            "key-round",
            "scale",
            "stethoscope",
            "gift",
            "shopping-bag",
            "keyboard",
            "laptop",
            "monitor",
            "smartphone",
        ],
    ),
    ("Places", &["house", "building-2", "store", "map", "map-pin", "globe", "orbit", "plane", "car", "cloud", "sun", "moon"]),
];

/// The glyph a group's icon names, None for an emoji, a monogram or a name this version has not.
fn group_glyph(own: Option<&str>) -> Option<&'static str> {
    let name = own?.strip_prefix("iconly:")?;
    GROUP_GLYPHS.iter().flat_map(|(_, names)| *names).find(|glyph| **glyph == name).copied()
}

/// A thread group's icon in its color, with letters of `size` px: a glyph, an emoji or a monogram.
pub fn group_mark(own: Option<&str>, color: Option<&str>, size: f32, cx: &App) -> Div {
    let glyph = group_glyph(own);
    let mark = text(div(), 600, size, size).data("class", "sb-group-icon").when_some(color, |mark, color| mark.data("color", color)).when_some(glyph, |mark, glyph| mark.data("glyph", glyph));
    let mark = mark.flex().flex_none().items_center().justify_center().min_w(px(16.)).text_color(color.and_then(|color| group_color(color, cx)).unwrap_or(look(cx).text_secondary));
    match own.filter(|own| !own.starts_with("iconly:")) {
        Some(own) => mark.child(own.to_string()),
        None => mark.child(icon(glyph.unwrap_or("layers"), size * 1.15)),
    }
}

/// A project's icon: its glyph, image or emoji, else its two letters on a tile of its color; a session without a project
/// has a sheet.
pub fn project_mark(label: &str, own: Option<&str>, scratch: bool, cx: &App) -> Div {
    let look = look(cx);
    let tile = div().flex().flex_none().items_center().justify_center().size(px(16.)).overflow_hidden().rounded(radius::SM);
    if let Some(name) = own.and_then(|own| own.strip_prefix("iconly:")).and_then(|name| PROJECT_GLYPHS.iter().find(|glyph| **glyph == name)) {
        return tile.bg(look.surface_muted).text_color(look.foreground).child(icon(name, 16.));
    }
    if let Some(own) = own.filter(|own| !own.is_empty()) {
        let image = if own.starts_with("http:") || own.starts_with("https:") || own.starts_with("data:") {
            Some(img(own.to_string()))
        } else {
            own.starts_with('/').then(|| img(std::path::PathBuf::from(own)))
        };
        return match image {
            Some(image) => tile.child(image.size_full().object_fit(gpui_kit::ObjectFit::Contain)),
            None => tile.text_size(px(13.)).line_height(relative(1.)).child(own.to_string()),
        };
    }
    if scratch {
        return tile.bg(look.surface_muted).text_color(look.text_secondary).child(icon("file-text", 12.));
    }
    let color = palette(identity::color(label), cx);
    // The web draws letters of 8.25 px, stretched to 6 px each and, as our copy of the font has no bold, thickened by the
    // browser on every side. A larger letter drawn twice, half a pixel apart in the middle of its 6 px, comes to the same.
    let monogram = identity::monogram(label);
    let letters = monogram.chars().map(|letter| {
        let letter = letter.to_string();
        let again = div().data("again", "").absolute().top_0().left(px(0.25)).right(px(-0.25)).flex().justify_center().child(letter.clone());
        div().relative().flex().flex_none().justify_center().w(px(6.)).child(div().relative().left(px(-0.25)).child(letter)).child(again)
    });
    let letters = div().flex().items_center().font_family(mono_family(cx)).font_weight(FontWeight::BOLD).text_size(px(9.)).line_height(px(11.)).children(letters);
    tile.bg(fade(color, 0.14)).text_color(color).child(letters)
}

/// The mark of a session's agent, under a line of its account's color.
pub fn agent_mark(agent: &str, accent: Option<&str>, cx: &App) -> AnyElement {
    let color = accent.map(css);
    let mark = div()
        .id("agent")
        .when_some(accent, |mark, accent| mark.data("agent-accent", accent))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .text_color(color.unwrap_or(look(cx).text_muted))
        .child(brand(if has_brand(agent) { agent } else { "agent" }, 14.))
        .children(color.map(|color| div().absolute().left_0().right_0().bottom_0().h(px(2.)).bg(color)));
    tooltip::tip(mark, agent.to_string().into()).into_any_element()
}

/// `now`, `5m`, `3h`, `2d`: core's words for the times kept here, both in milliseconds.
pub fn ago(at: i64, now: i64) -> String {
    match (now - at).max(0) / 60_000 {
        0 => "now".into(),
        minutes @ 1..60 => format!("{minutes}m"),
        minutes @ 60..1440 => format!("{}h", minutes / 60),
        minutes => format!("{}d", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_said_in_its_largest_unit() {
        let minute = 60_000;
        assert_eq!([0, 59 * 1000, minute, 59 * minute, 60 * minute, 1439 * minute, 1440 * minute].map(|passed| ago(0, passed)), ["now", "now", "1m", "59m", "1h", "23h", "1d"]);
        assert_eq!(ago(minute, 0), "now");
    }

    #[test]
    fn every_color_is_one() {
        for color in PROJECT_COLORS.iter().flat_map(|(light, dark)| [light, dark]) {
            assert!(color::parse(color, &|_| None).is_some(), "{color}");
        }
        assert_eq!(["#3b82f6", "#3B82F6", "#3b82f", "#3b82fg", "3b82f6", "blue"].map(is_custom_color), [true, true, false, false, false, false]);
    }

    #[test]
    fn a_groups_icon_is_a_glyph_only_by_a_name_of_the_picker() {
        assert_eq!([Some("iconly:rocket"), Some("iconly:yacht"), Some("🚀"), None].map(group_glyph), [Some("rocket"), None, None, None]);
    }

    #[test]
    fn every_glyph_of_the_picker_is_an_icon() {
        use gpui_kit::AssetSource as _;
        for name in GROUP_GLYPHS.iter().flat_map(|(_, names)| *names) {
            assert!(crate::ui::icons::Icons.load(&format!("icons/{name}.svg")).unwrap().is_some(), "{name} draws nothing");
        }
    }
}
