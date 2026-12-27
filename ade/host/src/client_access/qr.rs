//! The QR code of a pairing link, so a phone's camera opens it. Byte mode, error correction level M, versions 1 to 10
//! (up to 213 bytes), laid out as ISO/IEC 18004 says. Rust draws it and the page shows the path: the link, which
//! carries the one-time code, is handed to no script and no service.

/// Level M: error correction codewords per block, then the count and data size of the short blocks and of the long.
const BLOCKS: [(usize, usize, usize, usize, usize); 10] =
    [(10, 1, 16, 0, 0), (16, 1, 28, 0, 0), (26, 1, 44, 0, 0), (18, 2, 32, 0, 0), (24, 2, 43, 0, 0), (16, 4, 27, 0, 0), (18, 4, 31, 0, 0), (22, 2, 38, 2, 39), (22, 3, 36, 2, 37), (26, 4, 43, 1, 44)];
/// The centers of the alignment patterns, per version.
const ALIGNMENT: [&[usize]; 10] = [&[], &[6, 18], &[6, 22], &[6, 26], &[6, 30], &[6, 34], &[6, 22, 38], &[6, 24, 42], &[6, 26, 46], &[6, 28, 50]];
/// The light border a reader needs around the code, in modules.
pub const QUIET: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matrix {
    pub size: usize,
    /// Row by row; true is a dark module.
    dark: Vec<bool>,
}

impl Matrix {
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    /// The dark modules as SVG path data in a square of `size + 2 * QUIET` units, one rectangle per run in a row.
    pub fn path(&self) -> String {
        let mut path = String::new();
        for y in 0..self.size {
            let mut x = 0;
            while x < self.size {
                if !self.dark(x, y) {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < self.size && self.dark(x, y) {
                    x += 1;
                }
                let run = x - start;
                path.push_str(&format!("M{},{}h{run}v1h-{run}z", start + QUIET, y + QUIET));
            }
        }
        path
    }
}

fn data_codewords(version: usize) -> usize {
    let (_, short, short_len, long, long_len) = BLOCKS[version - 1];
    short * short_len + long * long_len
}

/// The bits of the byte count: 8 up to version 9, 16 from version 10.
fn count_bits(version: usize) -> usize {
    if version < 10 { 8 } else { 16 }
}

/// How many bytes version `version` holds.
fn capacity(version: usize) -> usize {
    (data_codewords(version) * 8 - 4 - count_bits(version)) / 8
}

/// The code for `data`, in the smallest version that holds it; None when it is longer than 213 bytes.
pub fn encode(data: &[u8]) -> Option<Matrix> {
    let version = (1..=BLOCKS.len()).find(|&version| data.len() <= capacity(version))?;
    let codewords = codewords(data, version);
    (0..8).map(|mask| draw(version, &codewords, mask)).min_by_key(penalty)
}

/// The data codewords with their error correction, interleaved as the symbol stores them.
fn codewords(data: &[u8], version: usize) -> Vec<u8> {
    let total = data_codewords(version);
    let mut bits = Bits::default();
    bits.push(0b0100, 4);
    bits.push(data.len() as u32, count_bits(version));
    for &byte in data {
        bits.push(u32::from(byte), 8);
    }
    bits.push(0, (total * 8 - bits.len).min(4));
    bits.push(0, (8 - bits.len % 8) % 8);
    let mut bytes = bits.bytes;
    for pad in [0xEC, 0x11].iter().cycle().take(total - bytes.len()) {
        bytes.push(*pad);
    }
    let (ecc, short, short_len, long, long_len) = BLOCKS[version - 1];
    let divisor = divisor(ecc);
    let mut blocks = Vec::new();
    let mut rest = &bytes[..];
    for len in std::iter::repeat_n(short_len, short).chain(std::iter::repeat_n(long_len, long)) {
        let (block, after) = rest.split_at(len);
        blocks.push((block, remainder(block, &divisor)));
        rest = after;
    }
    let mut out = Vec::with_capacity(total + ecc * blocks.len());
    for at in 0..short_len.max(long_len) {
        out.extend(blocks.iter().filter_map(|(block, _)| block.get(at)));
    }
    for at in 0..ecc {
        out.extend(blocks.iter().map(|(_, check)| check[at]));
    }
    out
}

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    len: usize,
}

impl Bits {
    /// Appends the low `count` bits of `value`, the highest first.
    fn push(&mut self, value: u32, count: usize) {
        for at in (0..count).rev() {
            if self.len.is_multiple_of(8) {
                self.bytes.push(0);
            }
            if value >> at & 1 == 1 {
                *self.bytes.last_mut().unwrap() |= 0x80 >> (self.len % 8);
            }
            self.len += 1;
        }
    }
}

/// The product of two elements of GF(2^8) under the code's polynomial x^8 + x^4 + x^3 + x^2 + 1.
fn multiply(x: u8, y: u8) -> u8 {
    let mut z = 0u8;
    for at in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x1D);
        z ^= ((y >> at) & 1) * x;
    }
    z
}

/// The Reed-Solomon generator of `degree`, without its leading 1, the highest power first.
fn divisor(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for at in 0..degree {
            result[at] = multiply(result[at], root);
            if at + 1 < degree {
                result[at] ^= result[at + 1];
            }
        }
        root = multiply(root, 2);
    }
    result
}

fn remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut result = vec![0u8; divisor.len()];
    for &byte in data {
        let factor = byte ^ result.remove(0);
        result.push(0);
        for (kept, &term) in result.iter_mut().zip(divisor) {
            *kept ^= multiply(term, factor);
        }
    }
    result
}

/// A symbol being drawn: `fixed` marks the modules that are not data.
struct Canvas {
    size: usize,
    dark: Vec<bool>,
    fixed: Vec<bool>,
}

impl Canvas {
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.fixed[y * self.size + x] = true;
    }

    /// A finder pattern with its light separator, centered on `(x, y)`; the part off the symbol is not drawn.
    fn finder(&mut self, x: isize, y: isize) {
        for dy in -4..=4isize {
            for dx in -4..=4isize {
                let (at_x, at_y) = (x + dx, y + dy);
                if at_x >= 0 && at_y >= 0 && (at_x as usize) < self.size && (at_y as usize) < self.size {
                    let ring = dx.abs().max(dy.abs());
                    self.set(at_x as usize, at_y as usize, ring != 2 && ring != 4);
                }
            }
        }
    }

    /// The 15 format bits, level M with `mask`, in both of their places, and the module that is always dark.
    fn format(&mut self, mask: u32) {
        let mut rest = mask;
        for _ in 0..10 {
            rest = (rest << 1) ^ ((rest >> 9) * 0x537);
        }
        let bits = (mask << 10 | rest) ^ 0x5412;
        let bit = |at: usize| bits >> at & 1 == 1;
        let size = self.size;
        for at in 0..6 {
            self.set(8, at, bit(at));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for at in 9..15 {
            self.set(14 - at, 8, bit(at));
        }
        for at in 0..8 {
            self.set(size - 1 - at, 8, bit(at));
        }
        for at in 8..15 {
            self.set(8, size - 15 + at, bit(at));
        }
        self.set(8, size - 8, true);
    }
}

/// The symbol of `version` holding `codewords` under mask pattern `mask`.
fn draw(version: usize, codewords: &[u8], mask: u32) -> Matrix {
    let size = version * 4 + 17;
    let mut canvas = Canvas { size, dark: vec![false; size * size], fixed: vec![false; size * size] };
    for at in 0..size {
        canvas.set(6, at, at % 2 == 0);
        canvas.set(at, 6, at % 2 == 0);
    }
    canvas.finder(3, 3);
    canvas.finder(size as isize - 4, 3);
    canvas.finder(3, size as isize - 4);
    let centers = ALIGNMENT[version - 1];
    let last = centers.len().saturating_sub(1);
    for (row, &y) in centers.iter().enumerate() {
        for (column, &x) in centers.iter().enumerate() {
            // The three corners with a finder pattern have no alignment pattern.
            if (row == 0 && column == 0) || (row == 0 && column == last) || (row == last && column == 0) {
                continue;
            }
            for dy in 0..5 {
                for dx in 0..5 {
                    let ring = (dx as isize - 2).abs().max((dy as isize - 2).abs());
                    canvas.set(x + dx - 2, y + dy - 2, ring != 1);
                }
            }
        }
    }
    canvas.format(mask);
    if version >= 7 {
        let mut rest = version as u32;
        for _ in 0..12 {
            rest = (rest << 1) ^ ((rest >> 11) * 0x1F25);
        }
        let bits = (version as u32) << 12 | rest;
        for at in 0..18 {
            let dark = bits >> at & 1 == 1;
            let (a, b) = (size - 11 + at % 3, at / 3);
            canvas.set(a, b, dark);
            canvas.set(b, a, dark);
        }
    }
    // The codewords go up and down in columns two modules wide, from the right; the vertical timing column is skipped.
    let mut bit = 0;
    let mut right = size as isize - 1;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        for step in 0..size {
            for side in 0..2 {
                let x = (right - side) as usize;
                let upward = (right + 1) & 2 == 0;
                let y = if upward { size - 1 - step } else { step };
                if canvas.fixed[y * size + x] {
                    continue;
                }
                // Past the last codeword the remainder bits stay light.
                let dark = codewords.get(bit >> 3).is_some_and(|byte| byte >> (7 - (bit & 7)) & 1 == 1);
                bit += 1;
                let flip = match mask {
                    0 => (x + y).is_multiple_of(2),
                    1 => y.is_multiple_of(2),
                    2 => x.is_multiple_of(3),
                    3 => (x + y).is_multiple_of(3),
                    4 => (x / 3 + y / 2).is_multiple_of(2),
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3).is_multiple_of(2),
                    _ => ((x + y) % 2 + x * y % 3).is_multiple_of(2),
                };
                canvas.dark[y * size + x] = dark != flip;
            }
        }
        right -= 2;
    }
    Matrix { size, dark: canvas.dark }
}

/// How hard a symbol is to read, by the standard's four rules; the mask with the lowest score is used.
fn penalty(matrix: &Matrix) -> u32 {
    let size = matrix.size;
    let mut score = 0u32;
    let lines = |horizontal: bool| (0..size).map(move |at| (0..size).map(move |along| if horizontal { (along, at) } else { (at, along) }));
    for horizontal in [true, false] {
        for line in lines(horizontal) {
            let cells: Vec<bool> = line.map(|(x, y)| matrix.dark(x, y)).collect();
            let mut run = 1;
            for at in 1..=size {
                if at < size && cells[at] == cells[at - 1] {
                    run += 1;
                    continue;
                }
                if run >= 5 {
                    score += run as u32 - 2;
                }
                run = 1;
            }
            // A finder-like 1:1:3:1:1 with four light modules on one side.
            const LIKE: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
            for window in cells.windows(11) {
                if window == LIKE || window.iter().rev().eq(LIKE.iter()) {
                    score += 40;
                }
            }
        }
    }
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let dark = matrix.dark(x, y);
            if dark == matrix.dark(x + 1, y) && dark == matrix.dark(x, y + 1) && dark == matrix.dark(x + 1, y + 1) {
                score += 3;
            }
        }
    }
    let dark = matrix.dark.iter().filter(|dark| **dark).count();
    let total = size * size;
    // Ten points for each 5% the dark share is away from half.
    score + ((dark * 20).abs_diff(total * 10).div_ceil(total) as u32).saturating_sub(1) * 10
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(matrix: &Matrix) -> Vec<String> {
        (0..matrix.size).map(|y| (0..matrix.size).map(|x| if matrix.dark(x, y) { '1' } else { '0' }).collect()).collect()
    }

    #[test]
    fn the_smallest_version_that_holds_the_data_is_used() {
        assert_eq!([1, 4, 9, 10].map(capacity), [14, 62, 180, 213]);
        for (len, size) in [(0, 21), (14, 21), (15, 25), (62, 33), (63, 37), (180, 53), (181, 57), (213, 57)] {
            assert_eq!(encode(&vec![b'a'; len]).unwrap().size, size, "{len} bytes");
        }
        assert!(encode(&[b'a'; 214]).is_none());
    }

    #[test]
    fn the_error_correction_is_the_standards() {
        // ISO/IEC 18004 Annex I: "01234567" as version 1-M data codewords and their ten check codewords.
        let data = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11];
        assert_eq!(remainder(&data, &divisor(10)), [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]);
        // A version with blocks of two sizes interleaves the short ones first and leaves no codeword out.
        let version = 8;
        let words = codewords(&[b'x'; 100], version);
        assert_eq!(words.len(), 242);
        // 154 data codewords in blocks of 38, 38, 39 and 39: the stream is 0x46 0x47, then 0x87 up to the 0x80 that
        // ends the data at 101, then 0xEC and 0x11 in turn. The symbol starts with the first codeword of each block.
        assert_eq!(&words[..4], &[0x46, 0x87, 0x87, 0x11], "codewords 0, 38, 76 and 115 of the stream");
        assert_eq!(&words[4..8], &[0x47, 0x87, 0x87, 0xEC], "codewords 1, 39, 77 and 116");
        // The two long blocks have one codeword more: they come last, before any error correction.
        assert_eq!(&words[152..154], &[0xEC, 0x11], "codewords 114 and 153");
    }

    #[test]
    fn a_symbol_has_its_finders_timing_and_format_under_every_mask() {
        let words = codewords(b"https://studio.example.ts.net/pair#token=ABCDEFGHJKLM", 4);
        for mask in 0..8 {
            let matrix = draw(4, &words, mask);
            let rows = rows(&matrix);
            assert_eq!(matrix.size, 33);
            assert_eq!(&rows[0][..8], "11111110");
            assert_eq!(&rows[1][..8], "10000010");
            assert_eq!(&rows[2][..8], "10111010");
            assert_eq!(&rows[6][..8], "11111110");
            assert_eq!(&rows[7][..8], "00000000");
            assert_eq!(&rows[0][25..], "11111110"[..8].chars().rev().collect::<String>());
            assert_eq!(&rows[32][..8], "11111110");
            assert_eq!(&rows[6][8..25], "10101010101010101", "the timing row alternates");
            assert!(matrix.dark(8, 25), "the dark module");
            // The alignment pattern of version 4, centered on (26, 26).
            assert_eq!(&rows[24][24..29], "11111");
            assert_eq!(&rows[25][24..29], "10001");
            assert_eq!(&rows[26][24..29], "10101");
            // The format bits read back as level M with this mask, in both copies.
            let first: Vec<bool> = (0..6).map(|at| (8, at)).chain([(8, 7), (8, 8), (7, 8)]).chain((9..15).map(|at| (14 - at, 8))).map(|(x, y)| matrix.dark(x, y)).collect();
            let second: Vec<bool> = (0..8).map(|at| (32 - at, 8)).chain((8..15).map(|at| (8, 18 + at))).map(|(x, y)| matrix.dark(x, y)).collect();
            assert_eq!(first, second);
            let bits = first.iter().enumerate().fold(0u32, |bits, (at, dark)| bits | u32::from(*dark) << at) ^ 0x5412;
            assert_eq!(bits >> 10, mask, "level M is 00, then the mask");
        }
    }

    #[test]
    fn the_path_covers_exactly_the_dark_modules_inside_the_quiet_zone() {
        let matrix = encode(b"http://127.0.0.1:4000/pair#token=ABCDEFGHJKLM").unwrap();
        let path = matrix.path();
        let mut covered = 0;
        for part in path.split('M').filter(|part| !part.is_empty()) {
            let (at, rest) = part.split_once('h').unwrap();
            let (x, y) = at.split_once(',').unwrap();
            let (x, y): (usize, usize) = (x.parse().unwrap(), y.parse().unwrap());
            let run: usize = rest.split_once('v').unwrap().0.parse().unwrap();
            assert!(x >= QUIET && y >= QUIET && x + run <= matrix.size + QUIET);
            for along in 0..run {
                assert!(matrix.dark(x - QUIET + along, y - QUIET));
            }
            covered += run;
        }
        assert_eq!(covered, matrix.dark.iter().filter(|dark| **dark).count());
    }

    /// Two decoders of macOS (CoreImage and Vision) read each of these symbols back as its text, drawn from this very
    /// path at 3, 4 and 8 pixels a module: three pairing links, and every version filled to its last byte. A symbol
    /// that changes has to be read by a decoder again before its digest is replaced here; how is in
    /// `plans/ade-t3-evidence/client-access.md`.
    #[test]
    fn the_symbols_a_decoder_read_are_the_ones_still_drawn() {
        const TEXT: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-._~:/?#[]@!$&'()*+,;=%ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let filled = |len: usize| String::from_utf8((0..len).map(|at| TEXT[(at * 7 + len) % TEXT.len()]).collect()).unwrap();
        let read = [
            ("http://127.0.0.1:4000/pair#token=ABCDEFGHJKLM".to_string(), 33, "69d360a95f8acfcb4f8924982c665fc247289e7ff725be27cc3619281c582da5"),
            ("https://studio.example.ts.net/pair#token=ABCDEFGHJKLM".to_string(), 33, "b5b56fe9fe46d39f17c8beafa49938f79c53016bb38d7b5dc3ace280c8a594fc"),
            (format!("https://{}.{}.example.ts.net:65535/pair#token=ABCDEFGHJKLM", "a".repeat(60), "b".repeat(59)), 53, "ad40af6c76a9badc6c01173d0e113cc679b3abf0c628f75831e66bb8f98ef736"),
            (filled(14), 21, "434cc0e7da7e3d5b16289f35b87a430115ab5b3d68a3b61d8033e02384eef6f4"),
            (filled(26), 25, "4135becff7e87f705dba973fb8a63cae787201c6f7bce4f559ed688ac8adc004"),
            (filled(42), 29, "2bff3d1551b24ba988ee0b8873eebb7b4195388109c022e3ae6b138b845af38c"),
            (filled(62), 33, "ee8f772a8839753e637c04109209ecac564178aee427ab978f7b3df2dc4c88ed"),
            (filled(84), 37, "a3ebc3b39aa5cc0c6f51b62bd1829c5ef71df195bd38975758f39f58a30fce66"),
            (filled(106), 41, "c9f0cb43e62cb7b4bf1d1be86dea88e6464c7369ed672ee725251be557c8d75e"),
            (filled(122), 45, "26243b53a07b3fe0f70e9daf4e3729f4e611d7e4d00b55de2611bd18da9b795b"),
            (filled(152), 49, "ee18c1be943f5eb93637fb17944f62ffff66fb0af47ea3a4b570d5823d4f1d70"),
            (filled(180), 53, "ac74e5f4ffbd85d625364a00f1f55ce20fb7f07f24cc3b15ac1e0bf69cfc7748"),
            (filled(213), 57, "d56972fbea977bc0bde96a52551cbee7a590f279f4280f8e77141309e57f0fb4"),
        ];
        for (text, size, digest) in read {
            let matrix = encode(text.as_bytes()).unwrap();
            assert_eq!((matrix.size, crate::client_access::secret::digest(&matrix.path()).as_str()), (size, digest), "{text}");
        }
    }
}
