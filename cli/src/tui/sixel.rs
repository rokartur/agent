//! Pictures for Windows Terminal, which draws Sixel (since 1.22) and not the Kitty graphics protocol.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use super::thumbnails::KittyPlacement;

/// Windows Terminal scales Sixel pixels as if every cell were a VT340's, whatever the font.
const CELL: (usize, usize) = (10, 20);
const COLORS: usize = 256;

type Geometry = (usize, usize, usize, usize);

/// The pictures on one terminal, by placement id. They live in the text cells: rewriting a row erases its part of them.
#[derive(Default)]
pub struct SixelState {
    active: HashMap<u32, (Geometry, String)>,
}

impl SixelState {
    /// The rows under pictures that left or moved, to rewrite so the old ones go.
    pub fn stale_rows(&self, desired: &[KittyPlacement]) -> Vec<usize> {
        let stays = |id: u32, at: Geometry| desired.iter().any(|p| p.id == id && geometry(p) == at);
        self.active.iter().filter(|(id, (at, _))| !stays(**id, *at)).flat_map(|(_, (at, _))| at.0..at.0 + at.3).collect()
    }

    /// Draws the pictures that are new, moved, or had one of their rows `rewritten`.
    pub fn sync(&mut self, desired: &[KittyPlacement], rewritten: &[usize]) -> String {
        let mut out = String::new();
        let mut active = HashMap::new();
        for p in desired {
            let at = geometry(p);
            let known = self.active.remove(&p.id);
            let intact = known.as_ref().is_some_and(|(old, _)| *old == at) && !rewritten.iter().any(|row| (p.row..p.row + p.rows).contains(row));
            let picture = match known {
                Some((old, picture)) if (old.2, old.3) == (p.cols, p.rows) => picture,
                _ => encode(&p.png_base64, p.cols, p.rows).unwrap_or_default(),
            };
            if !intact {
                let _ = write!(out, "\x1b7\x1b[{};{}H{picture}\x1b8", p.row + 1, p.col + 1);
            }
            active.insert(p.id, (at, picture));
        }
        self.active = active;
        out
    }
}

fn geometry(p: &KittyPlacement) -> Geometry {
    (p.row, p.col, p.cols, p.rows)
}

/// The PNG as a Sixel sequence that fills `cols` x `rows` cells; None when it cannot be decoded.
fn encode(png_base64: &str, cols: usize, rows: usize) -> Option<String> {
    let (width, height) = (cols * CELL.0, rows * CELL.1);
    let (palette, pixels) = indexed(&scaled(png_base64, width, height)?);
    // P2=1 leaves pixels no color sets as they are.
    let mut out = format!("\x1bP0;1;0q\"1;1;{width};{height}");
    for (index, color) in palette.iter().enumerate() {
        let [r, g, b] = color.map(|value| (u32::from(value) * 100 + 127) / 255);
        let _ = write!(out, "#{index};2;{r};{g};{b}");
    }
    for (number, band) in pixels.chunks(width * 6).enumerate() {
        if number > 0 {
            out.push('-');
        }
        let mut layers: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
        for (at, index) in band.iter().enumerate() {
            if let Some(index) = index {
                layers.entry(*index).or_insert_with(|| vec![0; width])[at % width] |= 1 << (at / width);
            }
        }
        for (index, layer) in layers {
            let _ = write!(out, "#{index}");
            for run in layer.chunk_by(|a, b| a == b) {
                let _ = write!(out, "!{}{}", run.len(), char::from(b'?' + run[0]));
            }
            out.push('$');
        }
    }
    out.push_str("\x1b\\");
    Some(out)
}

/// The picture at `width` x `height`, each pixel the average of the source pixels it covers, None where it is see-through.
fn scaled(png_base64: &str, width: usize, height: usize) -> Option<Vec<Option<[u8; 3]>>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(crate::image::unbase64(png_base64)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    // Gray and alpha, or RGB and alpha.
    let channels = info.color_type.samples();
    let covered = |at: usize, to: usize, from: usize| {
        let start = at * from / to;
        start..((at + 1) * from / to).max(start + 1)
    };
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let (mut sum, mut opacity, mut count) = ([0u64; 3], 0u64, 0u64);
            for row in covered(y, height, info.height as usize) {
                for column in covered(x, width, info.width as usize) {
                    let pixel = &data[row * info.line_size + column * channels..][..channels];
                    let alpha = u64::from(pixel[channels - 1]);
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += alpha * u64::from(pixel[if channels == 4 { channel } else { 0 }]);
                    }
                    opacity += alpha;
                    count += 1;
                }
            }
            pixels.push((opacity >= count * 128).then(|| sum.map(|total| (total / opacity) as u8)));
        }
    }
    Some(pixels)
}

/// The most used colors, and each pixel as an index into them. Colors that differ only in the low 3 bits share one entry.
fn indexed(pixels: &[Option<[u8; 3]>]) -> (Vec<[u8; 3]>, Vec<Option<usize>>) {
    let bucket = |color: [u8; 3]| color.map(|value| value >> 3);
    let mut buckets: BTreeMap<[u8; 3], ([u64; 3], u64)> = BTreeMap::new();
    for color in pixels.iter().flatten() {
        let (sum, count) = buckets.entry(bucket(*color)).or_default();
        for (total, value) in sum.iter_mut().zip(color) {
            *total += u64::from(*value);
        }
        *count += 1;
    }
    let mut colors: Vec<([u8; 3], [u8; 3], u64)> = buckets.into_iter().map(|(key, (sum, count))| (key, sum.map(|total| (total / count) as u8), count)).collect();
    colors.sort_by_key(|(_, _, count)| std::cmp::Reverse(*count));
    let palette: Vec<[u8; 3]> = colors.iter().take(COLORS).map(|(_, color, _)| *color).collect();
    let distance = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum::<u32>();
    let nearest: HashMap<[u8; 3], usize> =
        colors.iter().map(|(key, color, _)| (*key, (0..palette.len()).min_by_key(|&index| distance(palette[index], *color)).expect("a color was counted"))).collect();
    (palette, pixels.iter().map(|pixel| pixel.map(|color| nearest[&bucket(color)])).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_fills_its_cells_and_leaves_see_through_pixels_out() {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&[255, 0, 0, 255, 0, 0, 255, 0]).unwrap();
        // 20 px are three bands of 6 and one of 2.
        let full = "#0!5~!5?$";
        assert_eq!(encode(&crate::image::base64(&file), 1, 1).unwrap(), format!("\x1bP0;1;0q\"1;1;10;20#0;2;100;0;0{full}-{full}-{full}-#0!5B!5?$\x1b\\"));
        assert_eq!(encode("AAAA", 1, 1), None);
    }

    #[test]
    fn more_colors_than_the_palette_holds_go_to_the_nearest_one() {
        let pixels: Vec<_> = (0..=255u8).flat_map(|r| [0, 100, 200].map(|g| Some([r, g, r / 2]))).chain((0..32u8).flat_map(|r| (0..32u8).map(move |b| Some([r * 8, 50, b * 8])))).collect();
        let (palette, indices) = indexed(&pixels);
        assert_eq!(palette.len(), COLORS);
        assert!(indices.iter().all(|index| index.is_some_and(|index| index < COLORS)));
    }
}
