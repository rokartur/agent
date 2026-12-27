//! Ghostty's terminal colors and font, read from its config file, so ADE's terminals look like the user's Ghostty.

use std::path::{Path, PathBuf};

use libghostty_vt::color::Rgb;

#[derive(Debug, Default, PartialEq)]
pub struct GhosttyTheme {
    pub background: Option<Rgb>,
    pub foreground: Option<Rgb>,
    pub cursor: Option<Rgb>,
    pub selection_background: Option<Rgb>,
    pub selection_foreground: Option<Rgb>,
    /// Palette entries the theme sets, by index.
    pub palette: Vec<(u8, Rgb)>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
}

/// The user's Ghostty config with the theme it names applied first; None without a config file.
pub fn load() -> Option<GhosttyTheme> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let config_home = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    let configs = [config_home.join("ghostty/config"), home.join("Library/Application Support/com.mitchellh.ghostty/config")];
    let config = configs.iter().find_map(|path| std::fs::read_to_string(path).ok())?;
    let theme_dirs = [config_home.join("ghostty/themes"), PathBuf::from("/Applications/Ghostty.app/Contents/Resources/ghostty/themes")];
    Some(parse(&config, &theme_dirs))
}

/// Applies the theme named by `theme =` from one of `theme_dirs`, then every color and font key of `config`.
pub fn parse(config: &str, theme_dirs: &[PathBuf]) -> GhosttyTheme {
    let mut theme = GhosttyTheme::default();
    if let Some(name) = entries(config).filter(|(key, _)| *key == "theme").map(|(_, value)| dark_choice(value)).last()
        && let Some(text) = theme_dirs.iter().find_map(|dir| read_theme(dir, name))
    {
        apply(&text, &mut theme);
    }
    apply(config, &mut theme);
    theme
}

fn apply(config: &str, theme: &mut GhosttyTheme) {
    for (key, value) in entries(config) {
        match key {
            "background" => theme.background = color(value),
            "foreground" => theme.foreground = color(value),
            "cursor-color" => theme.cursor = color(value),
            "selection-background" => theme.selection_background = color(value),
            "selection-foreground" => theme.selection_foreground = color(value),
            "palette" => {
                let Some((index, rgb)) = value.split_once('=') else { continue };
                if let (Ok(index), Some(rgb)) = (index.trim().parse::<u8>(), color(rgb)) {
                    theme.palette.retain(|(set, _)| *set != index);
                    theme.palette.push((index, rgb));
                }
            }
            "font-family" if !value.is_empty() => theme.font_family = Some(value.to_string()),
            "font-size" => theme.font_size = value.parse().ok(),
            _ => {}
        }
    }
}

/// `key = value` lines; `#` starts a comment line, and quotes around a value are dropped.
fn entries(config: &str) -> impl Iterator<Item = (&str, &str)> {
    config.lines().map(str::trim).filter(|line| !line.starts_with('#')).filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        Some((key.trim(), value.trim().trim_matches('"')))
    })
}

/// `light:A,dark:B` names a theme per appearance; ADE's terminal takes the dark one.
fn dark_choice(value: &str) -> &str {
    value.split(',').find_map(|part| part.trim().strip_prefix("dark:")).unwrap_or(value).trim()
}

/// A theme name, or an absolute path to a theme file.
fn read_theme(dir: &Path, name: &str) -> Option<String> {
    let path = if Path::new(name).is_absolute() { PathBuf::from(name) } else { dir.join(name) };
    std::fs::read_to_string(path).ok()
}

/// Ghostty's own color syntax: hex with or without `#`, X11 names, `rgb:`.
fn color(value: &str) -> Option<Rgb> {
    Rgb::parse(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_keys_override_the_named_theme() {
        let dir = std::env::temp_dir().join(format!("ade-ghostty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Night"), "background = #101010\nforeground = #d0d0d0\npalette = 1=#ff0000\n").unwrap();
        let config = "# mine\ntheme = light:Day,dark:Night\nforeground = \"#eeeeee\"\npalette = 1 = #cc0000\npalette = 4=blue\nfont-family = \"JetBrains Mono\"\nfont-size = 14\n";
        let theme = parse(config, std::slice::from_ref(&dir));
        assert_eq!(theme.background, Some(Rgb { r: 0x10, g: 0x10, b: 0x10 }));
        assert_eq!(theme.foreground, Some(Rgb { r: 0xee, g: 0xee, b: 0xee }));
        assert_eq!(theme.palette, vec![(1, Rgb { r: 0xcc, g: 0, b: 0 }), (4, Rgb { r: 0, g: 0, b: 0xff })]);
        assert_eq!((theme.font_family.as_deref(), theme.font_size), (Some("JetBrains Mono"), Some(14.)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
