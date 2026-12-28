use ::image::codecs::jpeg::JpegEncoder;
use ::image::error::LimitErrorKind;
use ::image::imageops::FilterType;
use ::image::{DynamicImage, ImageDecoder, ImageError, ImageReader, ImageResult, Rgb, RgbImage};
use serde_json::{Value, json};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The key an image block carries its file's path under, until `Agent` moves it into a text the API takes.
pub const DROPPED_PATH: &str = "dropped_path";

/// Saves an image block's bytes for this run and returns the file's path.
pub fn save(block: &Value) -> Result<String, String> {
    let bytes = block["source"]["data"].as_str().and_then(unbase64).ok_or("The image has no data to save")?;
    let extension = sniffed_media_type(&bytes).ok_or("Not a PNG, JPEG, GIF or WebP image")?.trim_start_matches("image/");
    let (mut file, path) = crate::tools::private_file("image", extension)?;
    file.write_all(&bytes).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    Ok(path.display().to_string())
}

/// The image file a paste names: terminals paste a dropped file as its path, shell-escaped or quoted.
pub fn pasted_path(text: &str) -> Option<PathBuf> {
    let path = dropped_path(text);
    (media_type(&path).is_some() && path.is_file()).then_some(path)
}

/// The video file a paste names, the way `pasted_path` reads it.
pub fn pasted_video(text: &str) -> Option<PathBuf> {
    let path = dropped_path(text);
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    (["mp4", "mov", "m4v", "mkv", "webm", "avi"].contains(&extension.as_str()) && path.is_file()).then_some(path)
}

fn dropped_path(text: &str) -> PathBuf {
    let text = text.trim();
    let quoted = ['\'', '"'].into_iter().find_map(|quote| text.strip_prefix(quote)?.strip_suffix(quote));
    match quoted {
        Some(quoted) => PathBuf::from(quoted),
        // There a backslash separates folders, and a path with spaces comes quoted.
        None if cfg!(windows) => PathBuf::from(text),
        None => PathBuf::from(unescape(text)),
    }
}

/// Undoes shell escaping: `\x` becomes `x` for any `x`.
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.extend(chars.next()),
            _ => out.push(ch),
        }
    }
    out
}

/// The Anthropic API refuses images whose base64 data is over 5 MB; base64 carries 3 bytes in 4 chars.
const MAX_IMAGE_BYTES: u64 = (5 << 20) / 4 * 3;

/// A PNG, GIF or WebP over this becomes a JPEG. Each request uploads the whole history again, so an image's bytes are sent every turn.
const FIT_BYTES: usize = 500 << 10;

/// Larger files are not read at all: shrinking one would hold it whole in memory.
const MAX_SOURCE_BYTES: u64 = 100 << 20;

/// Reads an image file into an API image block.
pub fn block(path: &Path) -> Result<Value, String> {
    let metadata = std::fs::metadata(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    // /dev/zero has size 0 and never ends; reading a FIFO blocks.
    if !metadata.is_file() {
        return Err(format!("{} is not a regular file.", path.display()));
    }
    let size = metadata.len();
    if size > MAX_SOURCE_BYTES {
        return Err(format!(
            "{} is {}; images over {} are not attached. Shrink it first.",
            path.display(),
            crate::tools::format_size(size as usize),
            crate::tools::format_size(MAX_SOURCE_BYTES as usize)
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    bytes_block(bytes).map_err(|e| format!("{e}: {}", path.display()))
}

/// Requests with many images are refused when any image side is over 3000 px.
pub(crate) const MAX_IMAGE_SIDE: u32 = 3000;

fn bytes_block(mut bytes: Vec<u8>) -> Result<Value, String> {
    let mut media_type = sniffed_media_type(&bytes).ok_or("Not a PNG, JPEG, GIF or WebP image")?;
    let too_wide = dimensions(&bytes).is_some_and(|(width, height)| width.max(height) > MAX_IMAGE_SIDE);
    if too_wide || bytes.len() as u64 > MAX_IMAGE_BYTES {
        (media_type, bytes) = ("image/jpeg", compressed(&bytes)?);
    }
    Ok(base64_block(media_type, &bytes))
}

fn base64_block(media_type: &str, bytes: &[u8]) -> Value {
    json!({"type": "image", "source": {"type": "base64", "media_type": media_type, "data": base64(bytes)}})
}

/// Compresses the images in `messages` that are over `FIT_BYTES`, and brings all within `MAX_IMAGE_SIDE`, one thread per image.
/// A JPEG within the API's limits stays as it is: this runs again on a resume, and each new JPEG would lose more detail.
/// An image that cannot be decoded stays as it was; the API's own refusal then names it.
pub fn fit_history(messages: &mut [Value]) {
    let is_image = |block: &Value| block["type"] == "image";
    let mut images = Vec::new();
    for block in messages.iter_mut().filter_map(|message| message["content"].as_array_mut()).flatten() {
        if is_image(block) {
            images.push(block);
        } else if let Some(results) = block.get_mut("content").and_then(Value::as_array_mut) {
            images.extend(results.iter_mut().filter(|block| is_image(block)));
        }
    }
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    for batch in images.chunks_mut(cores) {
        std::thread::scope(|scope| {
            for image in batch {
                scope.spawn(|| fit_block(image));
            }
        });
    }
}

fn fit_block(block: &mut Value) -> Result<(), String> {
    let Some(data) = block["source"]["data"].as_str() else { return Ok(()) };
    // 64 KiB of base64 reaches the frame header of any JPEG but one with a huge EXIF block.
    let head = unbase64(&data[..data.len().min(1 << 16)]);
    let too_wide = head.as_deref().and_then(dimensions).is_some_and(|(width, height)| width.max(height) > MAX_IMAGE_SIDE);
    let is_jpeg = head.as_deref().and_then(sniffed_media_type) == Some("image/jpeg");
    let limit = if is_jpeg { MAX_IMAGE_BYTES as usize } else { FIT_BYTES };
    if !too_wide && data.len() <= limit.div_ceil(3) * 4 {
        return Ok(());
    }
    let bytes = unbase64(data).ok_or("An image in the session is not valid base64")?;
    let jpeg = compressed(&bytes)?;
    if too_wide || jpeg.len() < bytes.len() {
        *block = base64_block("image/jpeg", &jpeg);
    }
    Ok(())
}

/// A JPEG with every pixel of an image within `MAX_IMAGE_SIDE`. Quality 90 keeps small print on a map readable;
/// only an image over the API's byte limit goes below it.
fn compressed(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image = opaque(bytes)?;
    for quality in (10..=90).rev().step_by(10) {
        let jpeg = jpeg(&image, quality)?;
        if jpeg.len() as u64 <= MAX_IMAGE_BYTES {
            return Ok(jpeg);
        }
    }
    Err(format!("The image does not fit in {}", crate::tools::format_size(MAX_IMAGE_BYTES as usize)))
}

/// Width and height from the image header, None when the header is not one this reads.
pub(crate) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as u32);
    let le16 = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as u32);
    let le24 = |at: usize| Some(u32::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?, *bytes.get(at + 2)?, 0]));
    match sniffed_media_type(bytes)? {
        "image/png" => Some((u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?), u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?))),
        "image/gif" => Some((le16(6)?, le16(8)?)),
        "image/webp" => match bytes.get(12..16)? {
            b"VP8 " => Some((le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let bits = u32::from_le_bytes(bytes.get(21..25)?.try_into().ok()?);
                Some((1 + (bits & 0x3fff), 1 + ((bits >> 14) & 0x3fff)))
            }
            b"VP8X" => Some((1 + le24(24)?, 1 + le24(27)?)),
            _ => None,
        },
        _ => {
            // JPEG: walk the segments to the frame header (SOF0..SOF15 except DHT, JPG and DAC).
            let mut at = 2;
            loop {
                let marker = *bytes.get(at + 1)?;
                if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
                    return Some((be16(at + 7)?, be16(at + 5)?));
                }
                at += 2 + be16(at + 2)? as usize;
            }
        }
    }
}

/// A small file can decode to gigabytes, and a failed allocation ends the process.
const MAX_DECODED_BYTES: u64 = 512 << 20;

/// The image within `MAX_IMAGE_SIDE` and without transparency, which JPEG lacks. An animation keeps its first frame.
fn opaque(bytes: &[u8]) -> Result<DynamicImage, String> {
    let image = decoded(bytes).map_err(|e| format!("Cannot decode the image: {e}"))?;
    let image = if image.width().max(image.height()) > MAX_IMAGE_SIDE { image.resize(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE, FilterType::Lanczos3) } else { image };
    if !image.color().has_alpha() {
        return Ok(image.into_rgb8().into());
    }
    let image = image.into_rgba8();
    // Transparent pixels are usually stored as black, which would hide a screenshot's dark text.
    let on_white = |x, y| {
        let [red, green, blue, alpha] = image.get_pixel(x, y).0.map(u32::from);
        Rgb([red, green, blue].map(|color| ((color * alpha + 255 * (255 - alpha)) / 255) as u8))
    };
    Ok(RgbImage::from_fn(image.width(), image.height(), on_white).into())
}

fn decoded(bytes: &[u8]) -> ImageResult<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    if decoder.total_bytes() > MAX_DECODED_BYTES {
        return Err(ImageError::Limits(LimitErrorKind::InsufficientMemory.into()));
    }
    // A phone stores a portrait photo sideways with a note to turn it, and the new JPEG has no such note.
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn jpeg(image: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image.write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality)).map_err(|e| format!("Cannot write the image as JPEG: {e}"))?;
    Ok(out)
}

/// The API rejects a media type that disagrees with the bytes, and a `.png` file can hold a JPEG.
pub(crate) fn sniffed_media_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

// Tests: a cold powershell under the parallel test load passed 5 s on windows-latest (runs 43430121662, 43827333659).
pub(crate) const CLIPBOARD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 30 } else { 5 });

/// GDI+ cannot write a PNG to the unseekable stdout, so the image goes through a memory stream; exit 1 means no image.
const WINDOWS_CLIPBOARD_PNG: &str = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; \
    $image = [Windows.Forms.Clipboard]::GetImage(); if (-not $image) { exit 1 }; \
    $png = New-Object IO.MemoryStream; $image.Save($png, [Drawing.Imaging.ImageFormat]::Png); \
    $out = [Console]::OpenStandardOutput(); $png.WriteTo($out); $out.Flush()";

/// Reads the clipboard image into an API image block: `osascript` on macOS, PowerShell on Windows, `wl-paste` on Wayland,
/// `xclip` on X11.
pub fn from_clipboard() -> Result<Value, String> {
    if cfg!(target_os = "macos") {
        return from_macos_clipboard();
    }
    let (program, args): (&str, &[&str]) = if cfg!(windows) {
        ("powershell", &["-NoProfile", "-NonInteractive", "-STA", "-Command", WINDOWS_CLIPBOARD_PNG])
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ("wl-paste", &["--type", "image/png"])
    } else {
        ("xclip", &["-selection", "clipboard", "-target", "image/png", "-out"])
    };
    // Ctrl+V runs this on the UI thread; a clipboard owner that never answers would freeze the TUI.
    let output = crate::process::output_within(crate::process::command(program).args(args), CLIPBOARD_TIMEOUT).map_err(|e| format!("Cannot run {program}: {e}"))?.ok_or("Clipboard read timed out.")?;
    if !output.status.success() || sniffed_media_type(&output.stdout).is_none() {
        return Err("No image in the clipboard".into());
    }
    bytes_block(output.stdout)
}

/// Saves the clipboard image as PNG and reads it into an API image block.
fn from_macos_clipboard() -> Result<Value, String> {
    // Numbered: Ctrl+V can read while an empty paste still does.
    static READS: AtomicU32 = AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!("agent-clipboard-{}-{}.png", std::process::id(), READS.fetch_add(1, Ordering::Relaxed)));
    // The path goes in as an argument, so a `"` in $TMPDIR cannot end a string literal and run as AppleScript.
    let script = "on run argv\nset f to open for access (POSIX file (item 1 of argv)) with write permission\nset eof f to 0\nwrite (the clipboard as «class PNGf») to f\nclose access f\nend run";
    let output = crate::process::output_within(crate::process::command("osascript").args(["-e", script]).arg(&path), CLIPBOARD_TIMEOUT);
    let block = match output {
        Err(e) => Err(format!("Cannot run osascript: {e}")),
        Ok(None) => Err("Clipboard read timed out.".into()),
        Ok(Some(output)) if output.status.success() => block(&path),
        // -1700 is "can't make into type": the clipboard holds no image. Anything else (a sandbox denial) is shown.
        Ok(Some(output)) => match String::from_utf8_lossy(&output.stderr).trim() {
            stderr if stderr.contains("-1700") => Err("No image in the clipboard".into()),
            stderr => Err(format!("osascript: {stderr}")),
        },
    };
    let _ = std::fs::remove_file(&path);
    block
}

pub fn media_type(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    append_base64(&mut out, bytes);
    out
}

/// Uploads reserve their bounded output fallibly before accepting an answer.
pub(crate) fn append_base64(out: &mut String, bytes: &[u8]) {
    for chunk in bytes.chunks(3) {
        let mut padded = [0; 4];
        padded[1..=chunk.len()].copy_from_slice(chunk);
        let n = u32::from_be_bytes(padded);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(BASE64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
}

/// An image block from base64 bytes read on another computer, checked and shrunk like a file read here.
pub fn from_base64(data: &str) -> Result<Value, String> {
    bytes_block(unbase64(data).ok_or("The image is not valid base64")?)
}

pub(crate) fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for ch in text.bytes().take_while(|&ch| ch != b'=') {
        let value = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6 | value as u32) & 0xffffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ::image::ImageFormat;

    /// A 1x1 PNG.
    pub const PIXEL: [u8; 70] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
        0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64, 0x60, 0xf8, 0x5f, 0x0f, 0x00, 0x02, 0x87, 0x01, 0x80, 0xeb, 0x47, 0xba, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
        0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn base64_pads_short_chunks() {
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
        assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
        assert_eq!(unbase64("Zm9vYg==").unwrap(), b"foob");
        assert_eq!(unbase64("+/8=").unwrap(), [0xfb, 0xff]);
    }

    #[test]
    fn a_dropped_image_path_is_recognised() {
        let dir = std::env::temp_dir().join(format!("agent-image-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("capture screen (1) & co.png");
        std::fs::write(&file, b"png").unwrap();
        // Terminals escape a dropped path with backslashes only on macOS and Linux, where they are not separators.
        #[cfg(unix)]
        {
            let escaped = file.display().to_string().replace(' ', "\\ ").replace('(', "\\(").replace(')', "\\)").replace('&', "\\&");
            assert_eq!(pasted_path(&escaped), Some(file.clone()));
        }
        assert_eq!(pasted_path(&format!("'{}'", file.display())), Some(file.clone()));
        assert_eq!(pasted_path(&format!("\"{}\"", file.display())), Some(file.clone()));
        let plain = dir.join("plain.png");
        std::fs::write(&plain, b"png").unwrap();
        assert_eq!(pasted_path(&plain.display().to_string()), Some(plain));
        assert_eq!(pasted_path("just some text"), None);
        let video = dir.join("CleanShot at 12.33.49 PM.MP4");
        std::fs::write(&video, b"mp4").unwrap();
        assert_eq!(pasted_video(&format!("'{}'", video.display())), Some(video.clone()));
        assert_eq!(pasted_path(&format!("'{}'", video.display())), None);
        assert_eq!(pasted_video(&format!("'{}'", file.display())), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn media_type_follows_the_bytes_not_the_extension() {
        let file = std::env::temp_dir().join(format!("agent-jpeg-as-png-{}.png", std::process::id()));
        std::fs::write(&file, [0xff, 0xd8, 0xff, 0xe0]).unwrap();
        let block = block(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(block.unwrap()["source"]["media_type"], "image/jpeg");
    }

    #[test]
    fn an_image_over_the_api_limit_or_not_a_regular_file_is_refused_before_reading() {
        let file = std::env::temp_dir().join(format!("agent-big-image-{}.png", std::process::id()));
        std::fs::File::create(&file).unwrap().set_len(MAX_SOURCE_BYTES + 1).unwrap();
        let block = block(&file);
        std::fs::remove_file(&file).unwrap();
        assert!(block.unwrap_err().contains("images over"));
        let folder = std::env::temp_dir();
        assert_eq!(super::block(&folder).unwrap_err(), format!("{} is not a regular file.", folder.display()));
    }

    #[test]
    fn an_oversized_image_in_the_history_is_shrunk_to_the_side_limit() {
        let wide = png(3200, 160, || [9, 9, 9, 255]);
        assert_eq!(dimensions(&wide), Some((3200, 160)));

        let image = |bytes: &[u8]| json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": base64(bytes)}});
        let mut messages = [json!({"role": "user", "content": [{"type": "tool_result", "content": [image(&wide)]}, image(&PIXEL), {"type": "text", "text": "look"}]})];
        fit_history(&mut messages);
        let side = |block: &Value| dimensions(&unbase64(block["source"]["data"].as_str().unwrap()).unwrap());
        assert_eq!(side(&messages[0]["content"][0]["content"][0]), Some((3000, 150)));
        assert_eq!(messages[0]["content"][1], image(&PIXEL));
        assert_eq!(messages[0]["content"][2], json!({"type": "text", "text": "look"}));
    }

    fn png(width: u32, height: u32, mut pixel: impl FnMut() -> [u8; 4]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        ::image::RgbaImage::from_fn(width, height, |_, _| ::image::Rgba(pixel())).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// Noise, which compresses to about its raw size: 1.4 MB. Fully transparent, so on white it is one flat color.
    pub fn heavy_png() -> Vec<u8> {
        let mut seed = 88_172_645_463_325_252_u64;
        png(600, 600, || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            [seed as u8, (seed >> 8) as u8, (seed >> 16) as u8, 0]
        })
    }

    #[test]
    fn heavy_images_in_the_history_become_jpegs_on_white() {
        let heavy = heavy_png();
        let mut webp = Cursor::new(Vec::new());
        ::image::load_from_memory(&heavy).unwrap().write_to(&mut webp, ImageFormat::WebP).unwrap();
        let webp = webp.into_inner();
        assert!([&heavy, &webp].iter().all(|bytes| bytes.len() > FIT_BYTES && (bytes.len() as u64) < MAX_IMAGE_BYTES));
        let small = base64_block("image/png", &PIXEL);
        let mut messages = [json!({"role": "user", "content": [{"type": "tool_result", "content": [base64_block("image/png", &heavy)]}, small, base64_block("image/webp", &webp)]})];
        fit_history(&mut messages);
        let content = &messages[0]["content"];
        for block in [&content[0]["content"][0], &content[2]] {
            let jpeg = unbase64(block["source"]["data"].as_str().unwrap()).unwrap();
            assert_eq!((block["source"]["media_type"].as_str(), sniffed_media_type(&jpeg), dimensions(&jpeg)), (Some("image/jpeg"), Some("image/jpeg"), Some((600, 600))));
            assert!(::image::load_from_memory(&jpeg).unwrap().into_rgb8().pixels().all(|pixel| pixel.0 == [255; 3]));
        }
        assert_eq!(content[1], small);
    }

    #[test]
    fn compression_keeps_every_pixel_and_runs_once() {
        let mut seed = 1_u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        // Gray one-pixel detail: any resize averages it away.
        let original = png(1000, 500, || {
            let gray = random();
            [gray, gray, gray, 255]
        });
        // Colored noise takes more bytes than FIT_BYTES even as a JPEG.
        let heavy = png(1200, 1000, || [random(), random(), random(), 255]);
        assert!(original.len() > FIT_BYTES);
        let mut messages = [json!({"role": "user", "content": [base64_block("image/png", &original), base64_block("image/png", &heavy)]})];
        fit_history(&mut messages);
        let bytes = |index: usize| unbase64(messages[0]["content"][index]["source"]["data"].as_str().unwrap()).unwrap();
        let pixels = |bytes: &[u8]| ::image::load_from_memory(bytes).unwrap().into_luma8();
        let (before, after) = (pixels(&original), pixels(&bytes(0)));
        assert_eq!((sniffed_media_type(&bytes(0)), after.dimensions()), (Some("image/jpeg"), (1000, 500)));
        let difference: u64 = before.iter().zip(after.iter()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        assert!(difference / (1000 * 500) < 8, "{}", difference / (1000 * 500));
        assert_eq!(dimensions(&bytes(1)), Some((1200, 1000)));
        assert!(bytes(1).len() > FIT_BYTES);

        let once = messages.clone();
        fit_history(&mut messages);
        assert_eq!(messages, once, "a resume compresses the same image again");
    }

    #[test]
    fn a_photo_stored_sideways_is_turned_upright() {
        let mut photo = jpeg(&DynamicImage::new_rgb8(40, 20), 90).unwrap();
        // An EXIF block of one tag: orientation 6, turn a quarter clockwise.
        let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        photo.splice(2..2, *exif);
        assert_eq!(dimensions(&compressed(&photo).unwrap()), Some((20, 40)));
    }

    #[test]
    fn an_image_that_would_decode_to_gigabytes_is_refused() {
        let mut bomb = PIXEL.to_vec();
        bomb[16..24].copy_from_slice(&[0, 0, 0xff, 0xff, 0, 0, 0xff, 0xff]);
        // The header's checksum has to match, or the decoder refuses it for that.
        let mut crc = flate2::Crc::new();
        crc.update(&bomb[12..29]);
        bomb[29..33].copy_from_slice(&crc.sum().to_be_bytes());
        let error = opaque(&bomb).unwrap_err();
        assert!(error.contains("Memory limit"), "{error}");
    }

    #[test]
    fn an_image_over_the_byte_limit_is_reencoded_as_jpeg() {
        let mut heavy = PIXEL.to_vec();
        heavy.resize(MAX_IMAGE_BYTES as usize + 1, 0);
        let block = bytes_block(heavy).unwrap();
        assert_eq!(block["source"]["media_type"], "image/jpeg");
        let bytes = unbase64(block["source"]["data"].as_str().unwrap()).unwrap();
        assert_eq!(dimensions(&bytes), Some((1, 1)));
    }
}
