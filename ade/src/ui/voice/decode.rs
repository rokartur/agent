//! The samples of a sound file, for the systems without a decoder of their own: WAV, MP3, FLAC and Ogg with Opus or
//! Vorbis, which is what Chromium played there.

use std::io::Cursor;

/// A decoded sound, its channels one after the other in each frame.
pub struct Pcm {
    pub rate: u32,
    pub channels: usize,
    pub samples: Vec<i16>,
}

impl Pcm {
    fn new(rate: u32, channels: usize, samples: Vec<i16>) -> Option<Pcm> {
        (rate > 0 && channels > 0 && samples.len() >= channels).then_some(Pcm { rate, channels, samples })
    }

    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels
    }

    pub fn first_channel(&self) -> Vec<f32> {
        self.samples.iter().step_by(self.channels).map(|sample| f32::from(*sample) / 32_768.).collect()
    }
}

pub fn decode(bytes: &[u8]) -> Option<Pcm> {
    match bytes.first_chunk::<4>()? {
        b"RIFF" => wav(bytes),
        b"fLaC" => flac(bytes),
        b"OggS" => opus(bytes).or_else(|| vorbis(bytes)),
        _ => mp3(bytes),
    }
}

fn whole(sample: f32) -> i16 {
    (sample * 32_768.) as i16
}

fn wav(bytes: &[u8]) -> Option<Pcm> {
    let short = |at: usize| Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    let long = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
    if bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12, None);
    loop {
        let (tag, size, body) = (bytes.get(at..at + 4)?, long(at + 4)? as usize, at + 8);
        if tag == b"fmt " {
            // The kind of an extensible format is the start of its long name.
            let kind = if short(body)? == 0xFFFE { short(body + 24)? } else { short(body)? };
            format = Some((kind, short(body + 2)?, long(body + 4)?, short(body + 14)?));
        } else if tag == b"data" {
            let (kind, channels, rate, bits) = format?;
            // A recorder that was cut off leaves a size larger than the file.
            let data = &bytes[body..body.saturating_add(size).min(bytes.len())];
            let samples = match (kind, bits) {
                (1, 8) => data.iter().map(|byte| (i16::from(*byte) - 128) << 8).collect(),
                (1, 16) => data.as_chunks::<2>().0.iter().map(|sample| i16::from_le_bytes(*sample)).collect(),
                (1, 24) => data.as_chunks::<3>().0.iter().map(|[_, low, high]| i16::from_le_bytes([*low, *high])).collect(),
                (1, 32) => data.as_chunks::<4>().0.iter().map(|[_, _, low, high]| i16::from_le_bytes([*low, *high])).collect(),
                (3, 32) => data.as_chunks::<4>().0.iter().map(|sample| whole(f32::from_le_bytes(*sample))).collect(),
                (3, 64) => data.as_chunks::<8>().0.iter().map(|sample| whole(f64::from_le_bytes(*sample) as f32)).collect(),
                _ => return None,
            };
            return Pcm::new(rate, channels.into(), samples);
        }
        at = body.checked_add(size)?.checked_add(size % 2)?;
    }
}

fn flac(bytes: &[u8]) -> Option<Pcm> {
    let mut reader = claxon::FlacReader::new(Cursor::new(bytes)).ok()?;
    let about = reader.streaminfo();
    let bits = about.bits_per_sample;
    // What was read before the file breaks off still plays.
    let samples = reader.samples().map_while(Result::ok).map(|sample| if bits > 16 { sample >> (bits - 16) } else { sample << (16 - bits) } as i16).collect();
    Pcm::new(about.sample_rate, about.channels as usize, samples)
}

fn mp3(bytes: &[u8]) -> Option<Pcm> {
    if !nanomp3::detect(bytes) {
        return None;
    }
    let sound = nanomp3::decode_all::<i16>(bytes);
    let channels = match sound.channels? {
        nanomp3::Channels::Mono => 1,
        nanomp3::Channels::Stereo => 2,
    };
    Pcm::new(sound.sample_rate, channels, sound.samples)
}

fn vorbis(bytes: &[u8]) -> Option<Pcm> {
    use lewton::samples::InterleavedSamples;
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(bytes)).ok()?;
    let (rate, channels) = (reader.ident_hdr.audio_sample_rate, usize::from(reader.ident_hdr.audio_channels));
    let mut samples = Vec::new();
    while let Ok(Some(packet)) = reader.read_dec_packet_generic::<InterleavedSamples<i16>>() {
        samples.extend(packet.samples);
    }
    Pcm::new(rate, channels, samples)
}

fn opus(bytes: &[u8]) -> Option<Pcm> {
    /// Opus is always heard at this rate.
    const RATE: u32 = 48_000;
    /// The longest packet, 120 ms.
    const LONGEST: usize = 5_760;
    let mut packets = ogg::PacketReader::new(Cursor::new(bytes));
    let head = packets.read_packet().ok()??;
    let (serial, head) = (head.stream_serial(), head.data);
    if !head.starts_with(b"OpusHead") {
        return None;
    }
    let channels = usize::from(*head.get(9)?);
    let skipped = usize::from(u16::from_le_bytes([*head.get(10)?, *head.get(11)?])) * channels;
    let gain = 10_f32.powf(f32::from(i16::from_le_bytes([*head.get(16)?, *head.get(17)?])) / 256. / 20.);
    let mut decoder = if *head.get(18)? == 0 {
        let map: &[u8] = if channels == 2 { &[0, 1] } else { &[0] };
        opus_decoder::OpusMultistreamDecoder::new(RATE, channels, 1, channels.checked_sub(1)?, map)
    } else {
        opus_decoder::OpusMultistreamDecoder::new(RATE, channels, (*head.get(19)?).into(), (*head.get(20)?).into(), head.get(21..21 + channels)?)
    }
    .ok()?;
    let (mut samples, mut piece, mut end) = (Vec::new(), vec![0; LONGEST * channels], None);
    let mut tags = false;
    while let Ok(Some(packet)) = packets.read_packet() {
        if packet.stream_serial() != serial {
            continue;
        }
        if !std::mem::replace(&mut tags, true) {
            continue;
        }
        if let Ok(frames) = decoder.decode(&packet.data, &mut piece, false) {
            samples.extend_from_slice(&piece[..frames * channels]);
        }
        end = packet.last_in_stream().then(|| packet.absgp_page());
    }
    // The last page tells where the sound ends inside its last packet.
    if let Some(end) = end.and_then(|end| usize::try_from(end).ok()?.checked_mul(channels)) {
        samples.truncate(end);
    }
    samples.drain(..skipped.min(samples.len()));
    if gain != 1. {
        samples.iter_mut().for_each(|sample| *sample = (f32::from(*sample) * gain) as i16);
    }
    Pcm::new(RATE, channels, samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Half a second of 1 kHz, by ffmpeg.
    #[test]
    fn every_kind_of_sound_is_the_tone_that_was_recorded() {
        for (name, bytes, rate, channels) in [
            ("flac", &include_bytes!("../../../tests/fixtures/sounds/tone.flac")[..], 8_000, 2),
            ("mp3", include_bytes!("../../../tests/fixtures/sounds/tone.mp3"), 48_000, 1),
            ("ogg", include_bytes!("../../../tests/fixtures/sounds/tone.ogg"), 48_000, 2),
            ("opus", include_bytes!("../../../tests/fixtures/sounds/tone.opus"), 48_000, 2),
        ] {
            let pcm = decode(bytes).unwrap_or_else(|| panic!("{name} is not read"));
            assert_eq!((pcm.rate, pcm.channels), (rate, channels), "{name}");
            let seconds = pcm.frames() as f32 / rate as f32;
            assert!((0.49..0.58).contains(&seconds), "{name}: {seconds}");
            let sound = pcm.first_channel();
            let middle = &sound[sound.len() / 4..sound.len() / 2];
            let waves = middle.windows(2).filter(|pair| pair[0] < 0. && pair[1] >= 0.).count() as f32;
            let pitch = waves * rate as f32 / middle.len() as f32;
            assert!((pitch - 1_000.).abs() < 20., "{name}: {pitch}");
            let loudest = middle.iter().fold(0_f32, |most, sample| most.max(sample.abs()));
            assert!((0.08..0.2).contains(&loudest), "{name}: {loudest}");
        }
    }

    fn recorded(kind: u16, bits: u16, size: u32, data: &[u8]) -> Vec<u8> {
        let mut wav = b"RIFF\0\0\0\0WAVEjunk\x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
        wav.extend([kind, 1].iter().flat_map(|half| half.to_le_bytes()));
        wav.extend([8_000_u32, 0].iter().flat_map(|word| word.to_le_bytes()));
        wav.extend([0, bits].iter().flat_map(|half| half.to_le_bytes()));
        wav.extend(b"data");
        wav.extend(size.to_le_bytes());
        wav.extend(data);
        wav
    }

    #[test]
    fn a_wav_of_any_depth_is_read_even_when_it_was_cut_off() {
        let half = [1_073_741_824_i32.to_le_bytes(), i32::MIN.to_le_bytes()].concat();
        let float = [0.5_f32.to_le_bytes(), (-1_f32).to_le_bytes()].concat();
        for (kind, bits, data) in [(1, 8, &[192, 0][..]), (1, 16, &[0, 0x40, 0, 0x80]), (1, 24, &[9, 0, 0x40, 9, 0, 0x80]), (1, 32, &half), (3, 32, &float)] {
            assert_eq!(decode(&recorded(kind, bits, u32::MAX, data)).unwrap().samples, [16_384, i16::MIN], "{kind} {bits}");
        }
        assert!(decode(&recorded(2, 4, 2, &[0, 0])).is_none());
        for nothing in [&b""[..], b"RIFF", b"fLaC", b"OggS and no more", b"not a sound"] {
            assert!(decode(nothing).is_none());
        }
    }
}
