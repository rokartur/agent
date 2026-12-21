//! A screen image as the stream sends it: a 16-byte header, then the PNG or JPEG the device tool wrote. The header
//! is `ADF1`, then the frame's number, width and height, each a little-endian u32.

pub const MAGIC: &[u8; 4] = b"ADF1";
pub const HEADER: usize = 16;

/// The pixel size of a PNG or JPEG, from its header; None for anything else.
pub fn size(image: &[u8]) -> Option<(u32, u32)> {
    if image.len() >= 24 && image.starts_with(b"\x89PNG\r\n\x1a\n") && &image[12..16] == b"IHDR" {
        let width = u32::from_be_bytes(image[16..20].try_into().ok()?);
        let height = u32::from_be_bytes(image[20..24].try_into().ok()?);
        return (width > 0 && height > 0).then_some((width, height));
    }
    if image.starts_with(&[0xFF, 0xD8]) {
        return jpeg_size(image);
    }
    None
}

fn jpeg_size(image: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    while at + 4 <= image.len() {
        if image[at] != 0xFF {
            return None;
        }
        let marker = image[at + 1];
        // Fill bytes before a marker.
        if marker == 0xFF {
            at += 1;
            continue;
        }
        // Markers without a length.
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            at += 2;
            continue;
        }
        let length = u16::from_be_bytes([image[at + 2], image[at + 3]]) as usize;
        let start_of_frame = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if start_of_frame {
            let segment = image.get(at + 4..at + 2 + length)?;
            let height = u16::from_be_bytes([*segment.get(1)?, *segment.get(2)?]) as u32;
            let width = u16::from_be_bytes([*segment.get(3)?, *segment.get(4)?]) as u32;
            return (width > 0 && height > 0).then_some((width, height));
        }
        if length < 2 {
            return None;
        }
        at += 2 + length;
    }
    None
}

pub fn encode(seq: u32, width: u32, height: u32, image: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + image.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(image);
    out
}

/// A smallest valid PNG of `width` by `height` pixels, all black: the fake device tools of the tests write it.
#[cfg(test)]
pub fn png(width: u32, height: u32) -> Vec<u8> {
    // Stored (uncompressed) deflate blocks hold the scanlines: a filter byte and three bytes a pixel.
    let row = 1 + 3 * width as usize;
    let raw = vec![0u8; row * height as usize];
    let mut zlib = vec![0x78, 0x01];
    for (index, chunk) in raw.chunks(65535).enumerate() {
        let last = (index + 1) * 65535 >= raw.len();
        zlib.push(u8::from(last));
        zlib.extend_from_slice(&(chunk.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(chunk.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    let adler = {
        let (mut a, mut b) = (1u32, 0u32);
        for byte in &raw {
            a = (a + *byte as u32) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    };
    zlib.extend_from_slice(&adler.to_be_bytes());
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(&[kind, data].concat()).to_be_bytes());
        out
    };
    let mut ihdr = width.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &ihdr));
    out.extend(chunk(b"IDAT", &zlib));
    out.extend(chunk(b"IEND", &[]));
    out
}

#[cfg(test)]
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_and_jpeg_sizes_come_from_their_headers() {
        assert_eq!(size(&png(3, 2)), Some((3, 2)));
        // A JPEG's APP0 segment, then SOF0 with height 2556 and width 1179.
        let jpeg = [&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46][..], &[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x09, 0xFC, 0x04, 0x9B, 0x03], &[0u8; 9][..]].concat();
        assert_eq!(size(&jpeg), Some((1179, 2556)));
        assert_eq!(size(b"GIF89a....."), None);
        assert_eq!(size(&[0xFF, 0xD8, 0xFF]), None, "a cut JPEG has no size");
    }

    #[test]
    fn a_frame_is_its_header_then_the_image() {
        let frame = encode(7, 1080, 2400, b"img");
        assert_eq!(&frame[..4], MAGIC);
        assert_eq!(u32::from_le_bytes(frame[4..8].try_into().unwrap()), 7);
        assert_eq!(u32::from_le_bytes(frame[8..12].try_into().unwrap()), 1080);
        assert_eq!(u32::from_le_bytes(frame[12..16].try_into().unwrap()), 2400);
        assert_eq!(&frame[HEADER..], b"img");
    }
}
