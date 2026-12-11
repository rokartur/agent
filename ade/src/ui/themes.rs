//! Themes imported from a VS Code theme or a Ghostty theme file, kept as kit theme files in `~/.agents/app/themes`.
//! An import recolors ADE's own palette of the same mode, so radii, fonts and every token the source does not name
//! still fit together.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// WCAG AA for body text; muted text gets the large-text ratio.
const TEXT_CONTRAST: f64 = 4.5;
const MUTED_CONTRAST: f64 = 3.0;

/// Text tokens and the background each is read on.
const PAIRS: [(&str, &str, f64); 5] = [
    ("foreground", "background", TEXT_CONTRAST),
    ("sidebar.foreground", "sidebar.background", TEXT_CONTRAST),
    ("popover.foreground", "popover.background", TEXT_CONTRAST),
    ("primary.foreground", "primary.background", TEXT_CONTRAST),
    ("muted.foreground", "background", MUTED_CONTRAST),
];

/// Each kit token and the VS Code color keys that set it, first found wins.
const VSCODE: &[(&str, &[&str])] = &[
    ("background", &["editor.background"]),
    ("foreground", &["editor.foreground", "foreground"]),
    ("sidebar.background", &["sideBar.background"]),
    ("sidebar.foreground", &["sideBar.foreground"]),
    ("title_bar.background", &["titleBar.activeBackground"]),
    ("popover.background", &["editorWidget.background", "dropdown.background"]),
    ("popover.foreground", &["editorWidget.foreground", "dropdown.foreground"]),
    ("border", &["panel.border", "editorGroup.border", "sideBar.border", "contrastBorder"]),
    ("input.border", &["input.border"]),
    ("muted.foreground", &["descriptionForeground", "tab.inactiveForeground"]),
    ("caret", &["editorCursor.foreground"]),
    ("selection.background", &["editor.selectionBackground"]),
    ("primary.background", &["button.background"]),
    ("button.primary.background", &["button.background"]),
    ("primary.hover.background", &["button.hoverBackground", "button.background"]),
    ("button.primary.hover.background", &["button.hoverBackground", "button.background"]),
    ("primary.foreground", &["button.foreground"]),
    ("button.primary.foreground", &["button.foreground"]),
    ("list.hover.background", &["list.hoverBackground"]),
    ("list.active.background", &["list.activeSelectionBackground"]),
    ("ring", &["focusBorder"]),
    ("link", &["textLink.foreground"]),
    ("danger.background", &["errorForeground", "editorError.foreground"]),
];

pub fn dir(root: &Path) -> PathBuf {
    root.join("themes")
}

/// The imported themes by name, sorted.
pub fn names(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir(root)) else { return Vec::new() };
    let mut names: Vec<String> = entries.filter_map(|entry| entry.ok()?.path().file_stem()?.to_str().map(str::to_string)).collect();
    names.sort();
    names
}

/// The theme `name` as kit theme JSON with `ACCENT` still in it.
pub fn read(root: &Path, name: &str) -> Result<String, String> {
    let path = dir(root).join(format!("{name}.json"));
    std::fs::read_to_string(&path).map_err(|error| format!("Cannot read {}: {error}", path.display()))
}

/// Converts the VS Code theme (JSON with comments) or Ghostty theme at `file` and saves it; returns its name.
pub fn import(file: &Path, root: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(file).map_err(|error| format!("Cannot read {}: {error}", file.display()))?;
    let stem = file.file_stem().and_then(|stem| stem.to_str()).unwrap_or("Imported").to_string();
    let theme = match serde_json::from_str::<Value>(&without_comments(&text)) {
        Ok(json) => from_vscode(&json, &stem)?,
        Err(_) => from_ghostty(&text, &stem)?,
    };
    let name: String = theme["name"].as_str().unwrap_or(&stem).chars().map(|c| if c == '/' || c == '\\' { '-' } else { c }).collect();
    let name = name.trim_start_matches('.').to_string();
    std::fs::create_dir_all(dir(root)).map_err(|error| format!("Cannot create {}: {error}", dir(root).display()))?;
    let path = dir(root).join(format!("{name}.json"));
    std::fs::write(&path, serde_json::to_vec_pretty(&theme).expect("a Value serializes")).map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
    Ok(name)
}

fn from_vscode(json: &Value, stem: &str) -> Result<Value, String> {
    let colors = json["colors"].as_object().ok_or("A VS Code theme has a colors object; this file has none.")?;
    let found = |keys: &[&str]| keys.iter().find_map(|key| colors.get(*key)?.as_str().and_then(parse));
    let background = found(&["editor.background"]).ok_or("The theme sets no editor.background.")?;
    let foreground = found(&["editor.foreground", "foreground"]).unwrap_or(if luminance(background) < 0.5 { [0xd4, 0xd4, 0xd4, 0xff] } else { [0x33, 0x33, 0x33, 0xff] });
    let dark = match json["type"].as_str() {
        Some("light" | "hcLight") => false,
        Some(_) => true,
        None => luminance(background) < 0.5,
    };
    let name = json["name"].as_str().unwrap_or(stem);
    let overrides = VSCODE.iter().filter_map(|(token, keys)| Some((*token, found(keys)?))).collect();
    Ok(recolor(name, dark, background, foreground, overrides))
}

fn from_ghostty(text: &str, stem: &str) -> Result<Value, String> {
    let theme = crate::ui::ghostty::parse(text, &[]);
    let rgb = |color: libghostty_vt::color::Rgb| [color.r, color.g, color.b, 0xff];
    let (Some(background), Some(foreground)) = (theme.background, theme.foreground) else {
        return Err("Neither a VS Code theme nor a Ghostty theme with a background and a foreground.".into());
    };
    let (background, foreground) = (rgb(background), rgb(foreground));
    let mut overrides = Vec::new();
    for (token, color) in [("caret", theme.cursor), ("selection.background", theme.selection_background)] {
        overrides.extend(color.map(|color| (token, rgb(color))));
    }
    for (token, index) in [("danger.background", 1), ("success.background", 2), ("warning.background", 3), ("info.background", 4)] {
        overrides.extend(theme.palette.iter().find(|(set, _)| *set == index).map(|(_, color)| (token, rgb(*color))));
    }
    Ok(recolor(stem, luminance(background) < 0.5, background, foreground, overrides))
}

/// ADE's palette of the mode with each gray moved to the same place between the new background and foreground, then
/// the tokens the source names, then any text token that reads badly on its background set to black or white.
fn recolor(name: &str, dark: bool, background: [u8; 4], foreground: [u8; 4], overrides: Vec<(&str, [u8; 4])>) -> Value {
    let set: Value = serde_json::from_str(include_str!("../../assets/theme.json")).expect("assets/theme.json parses");
    let mut theme = set["themes"].as_array().expect("themes").iter().find(|theme| (theme["mode"] == "dark") == dark).expect("a theme per mode").clone();
    let colors = theme["colors"].as_object_mut().expect("colors");
    let base = |key: &str| parse(colors[key].as_str().expect("a color")).expect("a hex color");
    let (from, to) = (base("background")[0] as f64, base("foreground")[0] as f64);
    for value in colors.values_mut() {
        let Some(color) = value.as_str().and_then(parse).filter(|[r, g, b, _]| r == g && g == b) else { continue };
        let at = ((color[0] as f64 - from) / (to - from)).clamp(0., 1.);
        let mut mixed = mix(background, foreground, at);
        mixed[3] = color[3];
        *value = Value::String(hex(mixed));
    }
    for (token, color) in overrides {
        colors.insert(token.to_string(), Value::String(hex(color)));
    }
    for (text, under, ratio) in PAIRS {
        let (Some(fore), Some(back)) = (colors.get(text).and_then(Value::as_str).and_then(parse), colors.get(under).and_then(Value::as_str).and_then(parse)) else { continue };
        if contrast(fore, back) < ratio {
            let fixed = if contrast([0, 0, 0, 0xff], back) > contrast([0xff; 4], back) { [0, 0, 0, 0xff] } else { [0xff; 4] };
            colors.insert(text.to_string(), Value::String(hex(fixed)));
        }
    }
    let mut out = Map::new();
    out.insert("name".into(), Value::String(name.to_string()));
    for (key, value) in theme.as_object().expect("a theme object") {
        if key != "name" {
            out.insert(key.clone(), value.clone());
        }
    }
    Value::Object(out)
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
pub fn parse(color: &str) -> Option<[u8; 4]> {
    let hex = color.strip_prefix('#')?;
    let digits: Vec<u8> = hex.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    let pairs = |d: &[u8]| d.chunks(2).map(|pair| pair[0] * 16 + pair[1]).collect::<Vec<_>>();
    let channels = match digits.len() {
        3 | 4 => digits.iter().map(|d| d * 17).collect(),
        6 | 8 => pairs(&digits),
        _ => return None,
    };
    Some([channels[0], channels[1], channels[2], channels.get(3).copied().unwrap_or(0xff)])
}

fn hex([r, g, b, a]: [u8; 4]) -> String {
    if a == 0xff { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") }
}

fn mix(from: [u8; 4], to: [u8; 4], at: f64) -> [u8; 4] {
    let channel = |i: usize| (from[i] as f64 + (to[i] as f64 - from[i] as f64) * at).round() as u8;
    [channel(0), channel(1), channel(2), 0xff]
}

/// WCAG relative luminance, alpha ignored.
fn luminance(color: [u8; 4]) -> f64 {
    let linear = |c: u8| {
        let c = c as f64 / 255.;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2])
}

/// The WCAG contrast ratio, 1 to 21.
pub fn contrast(first: [u8; 4], second: [u8; 4]) -> f64 {
    let (a, b) = (luminance(first), luminance(second));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// VS Code theme files are JSON with `//` and `/* */` comments and trailing commas.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => while chars.next_if(|c| *c != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '*' && chars.next_if_eq(&'/').is_some() {
                        break;
                    }
                }
            }
            (',', _) => {
                let rest: String = chars.clone().collect();
                if !matches!(rest.trim_start().chars().next(), Some('}' | ']')) {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("ade-m15-themes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn color(theme: &Value, token: &str) -> [u8; 4] {
        parse(theme["colors"][token].as_str().unwrap()).unwrap()
    }

    #[test]
    fn an_imported_vscode_theme_passes_the_contrast_check_on_text_against_background() {
        let root = root("vscode");
        let file = root.join("dim.json");
        // A comment, a trailing comma and a foreground too dim to read on its background.
        let source = r##"{
            // Dim, from the marketplace
            "name": "Dim", "type": "dark",
            "colors": {
                "editor.background": "#1e1e1e", /* the editor */
                "editor.foreground": "#3a3a3a",
                "sideBar.background": "#252526",
                "button.background": "#0e639c",
                "button.foreground": "#ffffff",
                "editorCursor.foreground": "#aeafad",
            },
            "tokenColors": [{"settings": {"foreground": "#c586c0"}},]
        }"##;
        std::fs::write(&file, source).unwrap();
        let name = import(&file, &root).unwrap();
        assert_eq!((name.as_str(), names(&root)), ("Dim", vec!["Dim".to_string()]));
        let text = read(&root, &name).unwrap();
        let theme: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(theme["mode"], "dark");
        assert_eq!(color(&theme, "background"), [0x1e, 0x1e, 0x1e, 0xff]);
        assert_eq!(color(&theme, "caret"), [0xae, 0xaf, 0xad, 0xff]);
        for (text, under, ratio) in PAIRS {
            assert!(contrast(color(&theme, text), color(&theme, under)) >= ratio, "{text} on {under}");
        }
        let config: gpui_kit::component::ThemeConfig = serde_json::from_str(&text.replace("ACCENT", "#0a84ff")).unwrap();
        assert_eq!(config.name.as_ref(), "Dim");
    }

    #[test]
    fn a_ghostty_theme_imports_with_its_palette_and_a_light_one_as_light() {
        let root = root("ghostty");
        let file = root.join("Paper");
        std::fs::write(&file, "background = #f8f8f2\nforeground = #2a2a2a\npalette = 1=#c41a16\ncursor-color = #000000\n").unwrap();
        let theme: Value = serde_json::from_str(&read(&root, &import(&file, &root).unwrap()).unwrap()).unwrap();
        assert_eq!((theme["name"].as_str(), theme["mode"].as_str()), (Some("Paper"), Some("light")));
        assert_eq!(color(&theme, "danger.background"), [0xc4, 0x1a, 0x16, 0xff]);
        assert!(contrast(color(&theme, "foreground"), color(&theme, "background")) >= TEXT_CONTRAST);
        std::fs::write(&file, "not a theme").unwrap();
        assert!(import(&file, &root).is_err());
    }
}
