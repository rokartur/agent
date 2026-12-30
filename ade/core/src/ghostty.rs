//! The colors and font of the user's Ghostty, read from its config, so ADE's terminals look like it.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use libghostty_vt::color::Rgb;
use serde::Serialize;

#[derive(Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GhosttyLook {
    pub light: GhosttyColors,
    pub dark: GhosttyColors,
    pub font_family: Vec<String>,
    /// In points, as Ghostty has it.
    pub font_size: Option<f32>,
}

/// Each `#rrggbb`, or none where Ghostty's config and theme do not set one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GhosttyColors {
    pub background: Option<String>,
    pub foreground: Option<String>,
    pub cursor: Option<String>,
    pub selection_background: Option<String>,
    pub selection_foreground: Option<String>,
    pub palette: BTreeMap<u8, String>,
}

/// None without a config file.
pub fn load() -> Option<GhosttyLook> {
    let home = std::env::home_dir()?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|dir| dir.is_absolute()).unwrap_or_else(|| home.join(".config")).join("ghostty");
    let mut files = vec![config.join("config"), config.join("config.ghostty")];
    if cfg!(target_os = "macos") {
        let support = home.join("Library/Application Support/com.mitchellh.ghostty");
        files.extend([support.join("config"), support.join("config.ghostty")]);
    }
    let mut themes = vec![config.join("themes")];
    themes.extend(std::env::var_os("GHOSTTY_RESOURCES_DIR").map(|dir| PathBuf::from(dir).join("themes")));
    themes.extend(["/Applications/Ghostty.app/Contents/Resources/ghostty/themes", "/usr/share/ghostty/themes"].map(PathBuf::from));
    read(&home, &files, &themes)
}

/// Ghostty's order: `files` one after another, then each file a `config-file` names, a later value over an earlier one,
/// and all of them over the theme.
fn read(home: &Path, files: &[PathBuf], theme_dirs: &[PathBuf]) -> Option<GhosttyLook> {
    let mut queue: Vec<PathBuf> = files.iter().filter(|path| path.is_file()).cloned().collect();
    if queue.is_empty() {
        return None;
    }
    let mut seen = HashSet::new();
    let mut config = String::new();
    let mut next = 0;
    while let Some(path) = queue.get(next).cloned() {
        next += 1;
        if !seen.insert(path.clone()) {
            continue;
        }
        let Some(text) = read_file(&path) else { continue };
        for (_, value) in entries(&text).filter(|(key, value)| *key == "config-file" && !value.is_empty()) {
            let named = expand(home, value.trim_start_matches('?').trim_matches('"'));
            queue.push(path.parent().unwrap_or(home).join(named));
        }
        config.push_str(&text);
        config.push('\n');
    }

    let theme = entries(&config).filter(|(key, _)| *key == "theme").last().map_or("", |(_, value)| value);
    let colors = |mode: &str| {
        let mut colors = GhosttyColors::default();
        let name = expand(home, theme_for(theme, mode));
        if !name.as_os_str().is_empty()
            && let Some(text) = theme_dirs.iter().find_map(|dir| read_file(&dir.join(&name)))
        {
            paint(&text, &mut colors);
        }
        paint(&config, &mut colors);
        colors
    };
    let mut look = GhosttyLook { light: colors("light"), dark: colors("dark"), ..GhosttyLook::default() };
    for (key, value) in entries(&config) {
        match key {
            "font-family" if value.is_empty() => look.font_family.clear(),
            "font-family" => look.font_family.push(value.into()),
            "font-size" => look.font_size = value.parse().ok().filter(|size| (4. ..=100.).contains(size)),
            _ => {}
        }
    }
    Some(look)
}

/// A pipe or device named in a config would never end.
fn read_file(path: &Path) -> Option<String> {
    path.is_file().then(|| std::fs::read_to_string(path).ok())?
}

fn expand(home: &Path, path: &str) -> PathBuf {
    path.strip_prefix("~/").map_or_else(|| path.into(), |rest| home.join(rest))
}

/// `key = value` lines; `#` starts a comment line, and quotes around a value are dropped.
fn entries(config: &str) -> impl Iterator<Item = (&str, &str)> {
    config.lines().map(str::trim).filter(|line| !line.starts_with('#')).filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        Some((key.trim(), value.trim().trim_matches('"')))
    })
}

/// `light:A,dark:B` names a theme for each mode, anything else one theme for both.
fn theme_for<'a>(value: &'a str, mode: &str) -> &'a str {
    let named = value.split(',').filter_map(|part| part.split_once(':')).find(|(name, _)| name.trim() == mode);
    named.map_or(value, |(_, theme)| theme).trim()
}

fn paint(config: &str, colors: &mut GhosttyColors) {
    for (key, value) in entries(config) {
        match key {
            "background" => colors.background = color(value),
            "foreground" => colors.foreground = color(value),
            "cursor-color" => colors.cursor = color(value),
            "selection-background" => colors.selection_background = color(value),
            "selection-foreground" => colors.selection_foreground = color(value),
            "palette" => {
                if let Some((index, value)) = value.split_once('=')
                    && let (Ok(index), Some(color)) = (index.trim().parse(), color(value.trim()))
                {
                    colors.palette.insert(index, color);
                }
            }
            _ => {}
        }
    }
}

/// Ghostty's color syntax: hex with or without `#`, X11 names, `rgb:`. A keyword such as `cell-foreground` is none.
fn color(value: &str) -> Option<String> {
    let Rgb { r, g, b } = Rgb::parse(value).ok()?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}
