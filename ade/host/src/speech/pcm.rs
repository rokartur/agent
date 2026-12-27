//! The sound of a recording as numbers: how loud a moment was, where a WAV file keeps its samples and how long it
//! plays, and a WAV made from samples, for the fake engine and the tests.

/// The sample rate of every recording here: the one whisper and Apple's recognizer take.
pub(super) const RATE: u32 = 16_000;

/// Root-mean-square amplitude of mono samples, 0 to 1, scaled so a normal voice fills the meter.
pub(super) fn rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|&sample| sample * sample).sum();
    let rms = (sum_sq / samples.len() as f32).sqrt();
    // Speech typically sits around -24..-6 dBFS.
    (rms * 4.0).clamp(0.0, 1.0)
}

/// The level of 16-bit little-endian samples as they lie in a WAV file. An odd last byte is half a sample: left out.
pub(super) fn level_of(bytes: &[u8]) -> f32 {
    let (pairs, _half) = bytes.as_chunks::<2>();
    let samples: Vec<f32> = pairs.iter().map(|pair| f32::from(i16::from_le_bytes(*pair)) / f32::from(i16::MAX)).collect();
    rms_level(&samples)
}

/// Where a WAV file's samples start, and how many of its bytes play in a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Layout {
    pub(super) data: usize,
    pub(super) byte_rate: u32,
}

/// The layout of the WAV that starts with `bytes`; None for anything else, and for a header cut before its samples.
/// A recorder may put a `LIST` chunk before the samples, so the chunks are walked, not counted.
pub(super) fn layout(bytes: &[u8]) -> Option<Layout> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let number = |at: usize| bytes.get(at..at + 4).and_then(|four| four.try_into().ok()).map(u32::from_le_bytes);
    let (mut at, mut byte_rate) = (12usize, None);
    while at.checked_add(8).is_some_and(|end| end <= bytes.len()) {
        let (size, body) = (number(at + 4)? as usize, at + 8);
        match &bytes[at..at + 4] {
            b"fmt " => byte_rate = number(body + 8),
            b"data" => return Some(Layout { data: body, byte_rate: byte_rate? }),
            _ => {}
        }
        // A chunk of odd size is followed by one byte of padding.
        at = body.saturating_add(size).saturating_add(size & 1);
    }
    None
}

/// The samples of a 16-bit mono WAV at `RATE`, -1 to 1; None for any other sound.
pub(super) fn samples(wav: &[u8]) -> Option<Vec<f32>> {
    let layout = layout(wav).filter(|layout| layout.byte_rate == RATE * 2)?;
    let (pairs, _half) = wav[layout.data..].as_chunks::<2>();
    Some(pairs.iter().map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32768.0).collect())
}

/// How long a WAV plays, in seconds; 0 for anything that is not one. From the file's length, not the size its header
/// names, which a recorder writes last.
pub(super) fn seconds(wav: &[u8]) -> f32 {
    match layout(wav) {
        Some(layout) if layout.byte_rate > 0 => (wav.len() - layout.data) as f32 / layout.byte_rate as f32,
        _ => 0.0,
    }
}

/// A 16-bit mono WAV of `samples`.
pub(super) fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    // PCM, one channel.
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    // Two bytes a sample: the bytes a second, the bytes a frame, the bits a sample.
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

/// A quiet 440 Hz tone: what the fake engine "records".
pub(super) fn tone(seconds: f32) -> Vec<i16> {
    let count = (seconds.max(0.0) * RATE as f32) as usize;
    (0..count).map(|ix| ((ix as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.2 * f32::from(i16::MAX)) as i16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_gives_its_samples_and_another_sound_none() {
        assert_eq!(samples(&wav(&[0, i16::MIN, 16384], RATE)), Some(vec![0.0, -1.0, 0.5]));
        assert_eq!(samples(&wav(&[0], 48_000)), None);
        assert_eq!(samples(b"not a recording"), None);
    }

    #[test]
    fn silence_is_zero_and_a_loud_signal_fills_the_meter() {
        assert_eq!(rms_level(&[]), 0.0);
        assert_eq!(rms_level(&[0.0; 64]), 0.0);
        assert_eq!(rms_level(&[1.0; 64]), 1.0);
        let quiet = rms_level(&[0.05; 64]);
        assert!(quiet > 0.15 && quiet < 0.25, "{quiet}");
    }

    #[test]
    fn a_level_is_read_from_the_bytes_of_a_wav() {
        assert_eq!(level_of(&[]), 0.0);
        assert_eq!(level_of(&[0, 0, 0, 0]), 0.0);
        let loud: Vec<u8> = [i16::MAX, i16::MIN + 1].iter().flat_map(|sample| sample.to_le_bytes()).collect();
        assert_eq!(level_of(&loud), 1.0);
        // Half a sample at the end is not a sample.
        assert_eq!(level_of(&[0, 0, 0x7f]), 0.0);
        let tone = wav(&tone(0.1), RATE);
        let level = level_of(&tone[44..]);
        assert!(level > 0.5 && level < 0.62, "{level}");
    }

    #[test]
    fn a_wav_says_where_its_samples_are_and_how_long_it_plays() {
        let bytes = wav(&tone(0.5), RATE);
        assert_eq!(bytes.len(), 44 + 16_000);
        assert_eq!(layout(&bytes), Some(Layout { data: 44, byte_rate: 32_000 }));
        assert!((seconds(&bytes) - 0.5).abs() < 0.001);
        assert_eq!(seconds(&wav(&[], RATE)), 0.0);
    }

    #[test]
    fn a_chunk_before_the_samples_is_stepped_over() {
        let plain = wav(&[1, 2, 3], RATE);
        // ffmpeg writes its name in a LIST chunk between the format and the samples; this one has an odd size.
        let mut bytes = plain[..36].to_vec();
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&5u32.to_le_bytes());
        bytes.extend_from_slice(b"INFOx\0");
        bytes.extend_from_slice(&plain[36..]);
        assert_eq!(layout(&bytes), Some(Layout { data: 44 + 14, byte_rate: 32_000 }));
        assert_eq!(&bytes[layout(&bytes).unwrap().data..], &plain[44..]);
    }

    #[test]
    fn anything_else_is_not_a_wav() {
        assert_eq!(layout(b""), None);
        assert_eq!(layout(b"RIFF\0\0\0\0AVI "), None);
        assert_eq!(layout(b"ID3 not a wave file at all"), None);
        // A header cut before its samples, as a recorder's file is in its first moment.
        assert_eq!(layout(&wav(&[1, 2], RATE)[..40]), None);
        assert_eq!(seconds(b"ID3 not a wave file at all"), 0.0);
        // A chunk whose size runs past the file ends the walk.
        let mut broken = wav(&[], RATE)[..36].to_vec();
        broken.extend_from_slice(b"LIST");
        broken.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(layout(&broken), None);
    }
}
