//! A text of any size as lines (`file-preview-lines.ts` with its worker), and which of its rows show
//! (`file-preview-scroll.ts`).

use super::csv::Table;
use super::find::Pattern;

pub const MAX_LINES: usize = 5_000_000;
/// Finding stops counting here, so that one letter in a huge file stays quick.
pub const MAX_FOUND: usize = 100_000;

/// The bytes of a file and where each of its lines is; a line is decoded when it shows.
pub struct Lines {
    bytes: Vec<u8>,
    /// The start and end of each line, without its break. 32 bits hold any place in the 256 MiB the viewer opens.
    places: Vec<(u32, u32)>,
    pub truncated: bool,
}

impl Lines {
    pub fn new(bytes: Vec<u8>) -> Lines {
        Lines::within(bytes, MAX_LINES)
    }

    fn within(bytes: Vec<u8>, max: usize) -> Lines {
        let (mut places, mut start, mut at, mut truncated) = (Vec::new(), 0, 0, false);
        while at < bytes.len() {
            if places.len() == max {
                truncated = true;
                break;
            }
            let end = at;
            at += 1;
            match bytes[end] {
                b'\r' if bytes.get(at) == Some(&b'\n') => at += 1,
                b'\r' | b'\n' => {}
                _ => continue,
            }
            places.push((start as u32, end as u32));
            start = at;
        }
        // A last line break opens no empty line; an empty file has one.
        if !truncated && places.len() < max && (start < bytes.len() || places.is_empty()) {
            places.push((start as u32, bytes.len() as u32));
        }
        Lines { bytes, places, truncated }
    }

    pub fn line(&self, row: usize) -> String {
        let Some((start, end)) = self.places.get(row) else { return String::new() };
        String::from_utf8_lossy(&self.bytes[*start as usize..*end as usize]).into_owned()
    }
}

/// What the plain viewer and the table show.
pub enum Source {
    Lines(Lines),
    Table(Table),
}

/// A match: its row, its column in a table, and its bytes in the cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub row: usize,
    pub column: usize,
    pub range: std::ops::Range<usize>,
}

impl Source {
    pub fn count(&self) -> usize {
        match self {
            Source::Lines(lines) => lines.places.len(),
            Source::Table(table) => table.count,
        }
    }

    /// A line of a text; a table has none.
    pub fn line_of(&self, row: usize) -> String {
        if let Source::Lines(lines) = self { lines.line(row) } else { String::new() }
    }

    pub fn truncated(&self) -> bool {
        match self {
            Source::Lines(lines) => lines.truncated,
            Source::Table(table) => table.truncated,
        }
    }

    /// Every match of `query`, up to `MAX_FOUND`; `stop` ends an outdated search.
    pub fn find(&self, query: &str, stop: impl Fn() -> bool) -> Vec<Found> {
        let mut found = Vec::new();
        let Some(pattern) = Pattern::new(query) else { return found };
        let mut page = Vec::new();
        for row in 0..self.count() {
            if row % 1024 == 0 && stop() {
                break;
            }
            let cells = match self {
                Source::Lines(lines) => vec![lines.line(row)],
                Source::Table(table) => {
                    if row % super::csv::PAGE == 0 {
                        page = table.page(row / super::csv::PAGE);
                    }
                    std::mem::take(&mut page[row % super::csv::PAGE])
                }
            };
            for (column, cell) in cells.iter().enumerate() {
                for range in pattern.matches(cell) {
                    found.push(Found { row, column, range });
                    if found.len() == MAX_FOUND {
                        return found;
                    }
                }
            }
        }
        found
    }
}

/// The longest track a view scrolls: past it a step of the track is several rows, and the places stay exact.
const MAX_TRACK: f64 = 8_000_000.;

/// Rows of one height in a view `height` high.
#[derive(Clone, Copy)]
pub struct Track {
    pub count: usize,
    pub row: f64,
    pub height: f64,
}

impl Track {
    pub fn size(&self) -> f64 {
        (self.count as f64 * self.row).min(MAX_TRACK)
    }

    fn end(&self) -> f64 {
        (self.size() - self.height).max(0.)
    }

    fn scale(&self) -> f64 {
        if self.end() == 0. { 1. } else { (self.count as f64 * self.row - self.height) / self.end() }
    }

    /// The first row in view when the track stands at `top`, how far above the view it starts, and how many rows show.
    pub fn shown(&self, top: f64) -> (usize, f64, usize) {
        let logical = (top.clamp(0., self.end()) * self.scale()).round();
        let first = ((logical / self.row).floor().max(0.) as usize).min(self.count);
        let last = (((logical + self.height) / self.row).ceil() as usize).min(self.count);
        (first, logical - first as f64 * self.row, last - first)
    }

    /// Where the track stands with `index` in the middle.
    pub fn centered(&self, index: usize) -> f64 {
        (((index as f64 + 0.5) * self.row - self.height / 2.) / self.scale()).clamp(0., self.end())
    }
}
