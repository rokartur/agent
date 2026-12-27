//! Inline image thumbnails in the fullscreen TUI transcript via the Kitty graphics protocol (Windows Terminal: `sixel.rs`),
//! with click-to-enlarge preview metadata, `AGENT_IMAGE_THUMBNAILS=0` opt-out, and clean text fallback.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::Value;

/// Maximum base64 payload bytes per Kitty graphics protocol chunk.
const KITTY_CHUNK_BYTES: usize = 4096;

static NEXT_IMAGE_ID: AtomicU32 = AtomicU32::new(1);

/// Allocates a unique Kitty graphics image ID for a transcript attachment or enlarged preview.
pub fn next_image_id() -> u32 {
    NEXT_IMAGE_ID.fetch_add(1, Ordering::Relaxed)
}

/// Stored metadata and PNG payload for an attached or tool-referenced image in the transcript.
#[derive(Clone, Debug)]
pub struct ThumbnailAsset {
    pub id: u32,
    pub path: Option<PathBuf>,
    pub png_base64: Option<String>,
    pub dimensions: Option<(u32, u32)>,
}

/// The image attached under the tag that `row` shows after its `⎿`, where hidden characters in a file name are codes.
pub fn attached_in<'a>(images: &'a HashMap<String, ThumbnailAsset>, row: &super::render::Line) -> Option<(&'a String, &'a ThumbnailAsset)> {
    let row: String = row.iter().map(|s| s.text.as_str()).collect();
    let shown = row.trim().strip_prefix(super::render::span("⎿ ", super::render::PLAIN).text.as_str())?;
    images.iter().find(|(tag, _)| super::render::span(tag.as_str(), super::render::PLAIN).text == shown)
}

/// One Kitty graphics placement to draw on the current frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KittyPlacement {
    pub id: u32,
    pub row: usize,
    pub col: usize,
    pub cols: usize,
    pub rows: usize,
    pub png_base64: String,
}

/// The largest cell box within `max_cols` x `max_rows` that keeps the image's aspect ratio:
/// Kitty scales the image to fill both `c` and `r`, so a box of the wrong shape stretches it.
/// shortcut: assumes cells twice as tall as wide, query the cell size (CSI 16 t) if a font breaks that.
pub fn fit_cells(dimensions: Option<(u32, u32)>, max_cols: usize, max_rows: usize) -> (usize, usize) {
    let Some((width, height)) = dimensions.filter(|&(w, h)| w > 0 && h > 0) else { return (max_cols, max_rows) };
    let cols_for_full_height = max_rows as f64 * 2.0 * width as f64 / height as f64;
    if cols_for_full_height <= max_cols as f64 {
        return ((cols_for_full_height.round() as usize).max(1), max_rows);
    }
    let rows = max_cols as f64 * height as f64 / (2.0 * width as f64);
    (max_cols, (rows.round() as usize).max(1))
}

/// Whether to draw with Sixel: Windows Terminal, whose session variable also reaches WSL. Before 1.22 it ignores the sequence.
pub fn supports_sixel(env: impl Fn(&str) -> Option<String>) -> bool {
    env("WT_SESSION").is_some() && allows_graphics(env)
}

/// Whether the terminal supports inline Kitty graphics thumbnails and the user has not opted out.
pub fn supports_kitty_graphics(env: impl Fn(&str) -> Option<String>, is_windows: bool) -> bool {
    if !allows_graphics(&env) {
        return false;
    }
    if is_windows && env("WT_SESSION").is_none() && env("WEZTERM_EXECUTABLE").is_none() && env("TERM_PROGRAM").is_none() {
        return false;
    }
    if env("GHOSTTY_RESOURCES_DIR").is_some() || env("KITTY_WINDOW_ID").is_some() || env("WEZTERM_EXECUTABLE").is_some() {
        return true;
    }
    if let Some(tp) = env("TERM_PROGRAM") {
        let lower = tp.to_ascii_lowercase();
        if matches!(lower.as_str(), "ghostty" | "wezterm" | "rex") {
            return true;
        }
    }
    if let Some(term) = env("TERM") {
        let lower = term.to_ascii_lowercase();
        if lower.contains("kitty") {
            return true;
        }
    }
    false
}

fn allows_graphics(env: impl Fn(&str) -> Option<String>) -> bool {
    if env("AGENT_IMAGE_THUMBNAILS").is_some_and(|value| super::notify::is_off(&value)) {
        return false;
    }
    if env("TERM").is_some_and(|t| t == "dumb") {
        return false;
    }
    // Disable by default under tmux/screen unless explicit passthrough is opted in, so raw APC never leaks.
    if env("TMUX").is_some() || env("STY").is_some() {
        return false;
    }
    true
}

/// Encodes a PNG base64 payload as a chunked Kitty graphics transmit+display APC sequence.
pub fn encode_kitty_transmit(id: u32, png_base64: &str, cols: usize, rows: usize) -> String {
    if png_base64.is_empty() || cols == 0 || rows == 0 {
        return String::new();
    }
    let mut out = String::new();
    let bytes = png_base64.as_bytes();
    let mut offset = 0;
    let mut first = true;
    while offset < bytes.len() {
        let end = (offset + KITTY_CHUNK_BYTES).min(bytes.len());
        let more = usize::from(end < bytes.len());
        let chunk = std::str::from_utf8(&bytes[offset..end]).unwrap_or_default();
        if first {
            out.push_str(&format!("\x1b_Ga=T,f=100,i={id},c={cols},r={rows},q=2,m={more};{chunk}\x1b\\"));
            first = false;
        } else {
            out.push_str(&format!("\x1b_Gm={more};{chunk}\x1b\\"));
        }
        offset = end;
    }
    out
}

/// Encodes a Kitty graphics delete-by-ID sequence (quiet mode).
pub fn encode_kitty_delete(id: u32) -> String {
    format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\")
}

/// Encodes a Kitty graphics delete-all sequence (quiet mode) used on exit/clear.
pub fn encode_kitty_delete_all() -> String {
    "\x1b_Ga=d,d=A,q=2\x1b\\".to_string()
}

/// Extracts base64 PNG data and dimensions from an API image block (or local PNG file path).
pub fn asset_from_block(id: u32, path: Option<PathBuf>, block: &Value) -> ThumbnailAsset {
    let source = block.get("source");
    let media_type = source.and_then(|s| s.get("media_type")).and_then(Value::as_str);
    let data = source.and_then(|s| s.get("data")).and_then(Value::as_str);
    let (png_base64, dimensions) = match (media_type, data) {
        (Some(mt), Some(b64)) => {
            let bytes = crate::image::unbase64(b64);
            let dims = bytes.as_deref().and_then(crate::image::dimensions);
            let png = if mt == "image/png" { Some(b64.to_string()) } else { None };
            (png, dims)
        }
        _ => match path.as_deref().and_then(read_local_png) {
            Some((b64, dims)) => (Some(b64), dims),
            None => (None, None),
        },
    };
    ThumbnailAsset { id, path, png_base64, dimensions }
}

/// The first frame of a video as a thumbnail; without ffmpeg it has no picture.
/// shortcut: runs ffmpeg on the UI thread (a fraction of a second for a screen recording), move it to a thread if pastes stall.
pub fn video_frame(path: &Path) -> ThumbnailAsset {
    let mut command = crate::process::command("ffmpeg");
    command.args(["-nostdin", "-loglevel", "error", "-i"]).arg(path).args(["-frames:v", "1", "-vf", "scale='min(640,iw)':-2", "-f", "image2pipe", "-c:v", "png", "-"]);
    let png = command.output().ok().filter(|output| output.status.success() && !output.stdout.is_empty()).map(|output| output.stdout);
    ThumbnailAsset { id: next_image_id(), path: Some(path.to_path_buf()), dimensions: png.as_deref().and_then(crate::image::dimensions), png_base64: png.map(|png| crate::image::base64(&png)) }
}

/// A Kitty image id that changes with the picture, above the ids `next_image_id` hands out.
pub fn content_id(png_base64: &str) -> u32 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    png_base64.hash(&mut hasher);
    0x8000_0000 | hasher.finish() as u32
}

fn read_local_png(path: &Path) -> Option<(String, Option<(u32, u32)>)> {
    let bytes = std::fs::read(path).ok()?;
    let dims = crate::image::dimensions(&bytes);
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { Some((crate::image::base64(&bytes), dims)) } else { None }
}

/// Tracks active Kitty graphics placements for one attached terminal client so scrolled-out or moved
/// thumbnails are deleted cleanly and unchanged thumbnails are not re-transmitted on every frame.
#[derive(Default)]
pub struct KittyState {
    active: HashMap<u32, (usize, usize, usize, usize)>,
}

impl KittyState {
    /// Produces the minimal APC escape sequence to update the terminal from its previous placements
    /// to `desired`, saving and restoring the cursor position around graphics writes.
    pub fn sync(&mut self, desired: &[KittyPlacement]) -> String {
        let mut out = String::new();
        let mut next_active = HashMap::new();
        let mut to_draw = Vec::new();
        for p in desired {
            let geom = (p.row, p.col, p.cols, p.rows);
            next_active.insert(p.id, geom);
            if self.active.get(&p.id) != Some(&geom) {
                to_draw.push(p);
            }
        }
        // Delete placements that scrolled out of view, were dismissed, or moved.
        for (&id, &old_geom) in &self.active {
            if next_active.get(&id) != Some(&old_geom) {
                out.push_str(&encode_kitty_delete(id));
            }
        }
        if !to_draw.is_empty() {
            out.push_str("\x1b7"); // DECSC: save cursor
            for p in to_draw {
                out.push_str(&format!("\x1b[{};{}H", p.row + 1, p.col + 1));
                out.push_str(&encode_kitty_transmit(p.id, &p.png_base64, p.cols, p.rows));
            }
            out.push_str("\x1b8"); // DECRC: restore cursor
        }
        self.active = next_active;
        out
    }

    /// Clears all active Kitty graphics placements if any were transmitted.
    pub fn clear_all(&mut self) -> Option<String> {
        if self.active.is_empty() {
            return None;
        }
        self.active.clear();
        Some(encode_kitty_delete_all())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: Vec<(String, String)> = pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        move |name: &str| map.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    #[test]
    fn fit_cells_keeps_aspect_ratio_inside_the_box() {
        // 1700x550 screenshot in a 60x14 box: width-bound, 60 cols at 2:1 cells is 60*550/3400 = 9.7 rows.
        assert_eq!(fit_cells(Some((1700, 550)), 60, 14), (60, 10));
        // Square image: height-bound, 14 rows need 28 cols.
        assert_eq!(fit_cells(Some((500, 500)), 60, 14), (28, 14));
        assert_eq!(fit_cells(None, 60, 14), (60, 14));
        assert_eq!(fit_cells(Some((4000, 10)), 4, 1), (4, 1));
    }

    #[test]
    fn kitty_graphics_gating_respects_terminals_opt_out_and_multiplexers() {
        assert!(supports_kitty_graphics(env_from(&[("TERM_PROGRAM", "ghostty")]), false));
        assert!(supports_kitty_graphics(env_from(&[("TERM_PROGRAM", "rex"), ("TERM", "xterm-256color")]), false));
        assert!(supports_kitty_graphics(env_from(&[("KITTY_WINDOW_ID", "42")]), false));
        assert!(supports_kitty_graphics(env_from(&[("WEZTERM_EXECUTABLE", "C:\\wezterm.exe")]), true));
        assert!(!supports_kitty_graphics(env_from(&[("TERM_PROGRAM", "ghostty"), ("AGENT_IMAGE_THUMBNAILS", "0")]), false));
        assert!(!supports_kitty_graphics(env_from(&[("TERM_PROGRAM", "ghostty"), ("TMUX", "/tmp/tmux")]), false));
        assert!(!supports_kitty_graphics(env_from(&[("TERM", "dumb")]), false));
        assert!(!supports_kitty_graphics(env_from(&[("TERM_PROGRAM", "Apple_Terminal")]), false));
        assert!(!supports_kitty_graphics(env_from(&[("WT_SESSION", "abc")]), true));
        assert!(!supports_kitty_graphics(env_from(&[]), true));
        assert!(supports_sixel(env_from(&[("WT_SESSION", "abc")])));
        assert!(!supports_sixel(env_from(&[])));
        for off in [("AGENT_IMAGE_THUMBNAILS", "0"), ("TMUX", "/tmp/tmux"), ("STY", "1.pts")] {
            assert!(!supports_sixel(env_from(&[("WT_SESSION", "abc"), off])), "{off:?}");
        }
    }

    #[test]
    fn kitty_transmit_chunks_large_payloads_and_sync_cleans_up_scrolled_ids() {
        let big = "A".repeat(KITTY_CHUNK_BYTES + 10);
        let seq = encode_kitty_transmit(7, &big, 4, 2);
        assert!(seq.starts_with("\x1b_Ga=T,f=100,i=7,c=4,r=2,q=2,m=1;"));
        assert!(seq.ends_with("\x1b_Gm=0;AAAAAAAAAA\x1b\\"));

        let mut state = KittyState::default();
        let p1 = KittyPlacement { id: 1, row: 2, col: 4, cols: 4, rows: 2, png_base64: "AAAA".into() };
        let first = state.sync(std::slice::from_ref(&p1));
        assert!(first.contains("\x1b[3;5H"));
        assert!(first.contains("i=1,c=4,r=2"));
        // Same placement on next frame emits nothing.
        assert!(state.sync(std::slice::from_ref(&p1)).is_empty());
        // Scrolling out emits a delete for ID 1.
        let cleared = state.sync(&[]);
        assert_eq!(cleared, encode_kitty_delete(1));
    }
}
