//! `@rokartur/ui/kbd`, in the one size the app draws, `sm`.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Role, SharedString, StyleRefinement, Window, black, div, px};

use super::tabular;
use crate::look::page::length;
use crate::look::{fade, look, mix, shadow, text};

const MAC: bool = cfg!(target_os = "macos");

/// The caps of a shortcut, or one cap around what is given.
#[derive(IntoElement)]
pub struct Kbd {
    caps: Vec<AnyElement>,
    name: Option<SharedString>,
    tinted: bool,
    style: StyleRefinement,
}

impl Kbd {
    /// "alt+1", "enter", "l".
    pub fn new(keys: &str) -> Kbd {
        let keys: Vec<_> = keys.split('+').filter(|key| !key.is_empty()).map(key).collect();
        let name = keys.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(" ");
        Kbd { caps: keys.into_iter().map(|(glyph, _)| words(glyph)).collect(), name: Some(name.into()), tinted: false, style: StyleRefinement::default() }
    }

    /// A cap for each sign, as a command's key gives them: "⇧", "⌘", "K".
    pub fn signs(signs: Vec<String>) -> Kbd {
        let name = signs.join(" ");
        Kbd { caps: signs.into_iter().map(|sign| words(sign.into())).collect(), name: Some(name.into()), tinted: false, style: StyleRefinement::default() }
    }

    /// Its caps take the color of the text around them, for a ground that is not the window's.
    pub fn tinted(mut self) -> Kbd {
        self.tinted = true;
        self
    }

    /// One cap with `text` as it is, which a screen reader passes over.
    pub fn text(text: impl Into<SharedString>) -> Kbd {
        Kbd::cap(words(text.into()))
    }

    /// One cap around an icon, which a screen reader passes over.
    pub fn cap(child: impl IntoElement) -> Kbd {
        Kbd { caps: vec![child.into_any_element()], name: None, tinted: false, style: StyleRefinement::default() }
    }
}

impl Styled for Kbd {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The web's Inter has the up and down arrows and no other sign of a key: on macOS those come from this font.
const SIGNS: &str = "Lucida Grande";

#[derive(IntoElement)]
struct Glyph(SharedString);

/// A sign of a key in the weight 500, without a cap.
pub fn glyph(text: SharedString) -> AnyElement {
    words(text)
}

fn words(text: SharedString) -> AnyElement {
    Glyph(text).into_any_element()
}

impl RenderOnce for Glyph {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let sign = self.0.chars().any(|char| !char.is_ascii() && !"↑↓".contains(char));
        div().when(sign && MAC, |sign| sign.font_family(SIGNS).font_weight(gpui_kit::FontWeight::BOLD)).child(self.0)
    }
}

impl RenderOnce for Kbd {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = look(cx);
        let tint = self.tinted.then(|| window.text_style().color);
        let mut row = text(div(), 500, length(11.), length(11.)).flex().flex_none().items_center().gap(px(2.)).pb(px(1.)).whitespace_nowrap().font_family(look.popup.family.clone());
        row.style().refine(&self.style);
        let row = row.children(self.caps.into_iter().map(|child| {
            let cap = cap(cx).child(child);
            match tint {
                Some(color) => cap.border_color(fade(color, 0.12)).bg(fade(color, 0.1)).shadow(Vec::new()).text_color(fade(color, 0.8)),
                None => cap,
            }
        }));
        match self.name {
            Some(name) => row.id(name.clone()).role(Role::Label).aria_label(name).into_any_element(),
            None => row.into_any_element(),
        }
    }
}

fn cap(cx: &App) -> Div {
    let look = look(cx);
    let (edge, face, under) = if look.dark {
        (mix(look.foreground, 0.14, look.surface_raised), look.surface_raised, fade(black(), 0.5))
    } else {
        (mix(look.foreground, 0.13, look.surface), look.surface, mix(look.foreground, 0.17, look.surface))
    };
    let mut ledge = shadow(1., 1., 0., 0.);
    ledge.color = under;
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(18.))
        .min_w(px(18.))
        .px(px(4.))
        .rounded(px(5.))
        .border_1()
        .border_color(edge)
        .bg(face)
        .shadow(vec![ledge])
        .text_color(look.text_secondary)
        .font_features(tabular())
}

/// What a key's cap shows, and what it is called.
fn key(token: &str) -> (SharedString, String) {
    let id = token.trim().to_lowercase();
    let of = |mac: (&str, &str), pc: (&str, &str)| {
        let (glyph, name) = if MAC { mac } else { pc };
        (glyph.to_owned().into(), name.to_owned())
    };
    let same = |glyph: &str, name: &str| (glyph.to_owned().into(), name.to_owned());
    match id.as_str() {
        "mod" => key(if MAC { "meta" } else { "ctrl" }),
        "meta" | "cmd" | "command" | "win" | "super" => of(("⌘", "Command"), ("Win", "Windows")),
        "ctrl" | "control" => of(("⌃", "Control"), ("Ctrl", "Control")),
        "alt" | "option" | "opt" => of(("⌥", "Option"), ("Alt", "Alt")),
        "shift" => of(("⇧", "Shift"), ("Shift", "Shift")),
        "enter" | "return" => of(("↵", "Return"), ("Enter", "Enter")),
        "esc" | "escape" => same("Esc", "Escape"),
        "tab" => of(("⇥", "Tab"), ("Tab", "Tab")),
        "backspace" => of(("⌫", "Delete"), ("Backspace", "Backspace")),
        "delete" | "del" => of(("⌦", "Forward delete"), ("Del", "Delete")),
        "space" => same("Space", "Space"),
        "up" | "arrowup" => same("↑", "Up arrow"),
        "down" | "arrowdown" => same("↓", "Down arrow"),
        "left" | "arrowleft" => same("←", "Left arrow"),
        "right" | "arrowright" => same("→", "Right arrow"),
        "pageup" => same("PgUp", "Page up"),
        "pagedown" => same("PgDn", "Page down"),
        "plus" => same("+", "Plus"),
        "capslock" => of(("⇪", "Caps lock"), ("Caps", "Caps lock")),
        // Letters, digits, F1, Home and End: their own name with its first letter large.
        _ => {
            let mut rest = token.trim().chars();
            let name: String = rest.next().map(|first| first.to_uppercase().chain(rest).collect()).unwrap_or_default();
            (name.clone().into(), name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_glyphs_and_names() {
        let glyphs = |keys: &str| keys.split('+').map(|token| key(token).0.to_string()).collect::<Vec<_>>();
        assert_eq!(glyphs("l+9+f5+home+esc+left"), ["L", "9", "F5", "Home", "Esc", "←"]);
        #[cfg(target_os = "macos")]
        {
            assert_eq!(glyphs("mod+shift+alt+enter"), ["⌘", "⇧", "⌥", "↵"]);
            assert_eq!(key("alt").1, "Option");
        }
    }
}
