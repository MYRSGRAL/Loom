use crate::{FAILED_ANSWER, LoomBridgeAnswer, REFUSED_ANSWER, keep};
use loom_audio_payload::{Container, Error, Limits, Payload, PcmHeader, decode_file, decode_wave};

#[repr(C)]
pub struct LoomAudioProbe {
    kind: u8,
    executable: bool,
}

impl LoomAudioProbe {
    pub const FAILED: Self = Self {
        kind: 0,
        executable: true,
    };

    pub fn read(input: &[u8]) -> Self {
        let kind = match Container::sniff(input) {
            None => 0,
            Some(Container::Wav) => 1,
            Some(Container::Caf) => 2,
            Some(Container::M4a) => 3,
            Some(Container::Aac) => 4,
        };
        Self {
            kind,
            executable: Container::looks_executable(input),
        }
    }
}

#[repr(C)]
pub struct LoomAudioBounds {
    max_file_bytes: i64,
    max_seconds: f64,
    max_payload_bytes: i64,
    min_sample_rate: i64,
    max_sample_rate: i64,
    max_channels: i64,
}

impl From<LoomAudioBounds> for Limits {
    fn from(bounds: LoomAudioBounds) -> Self {
        Self {
            max_file_bytes: bounds.max_file_bytes,
            max_seconds: bounds.max_seconds,
            max_payload_bytes: bounds.max_payload_bytes,
            min_sample_rate: bounds.min_sample_rate,
            max_sample_rate: bounds.max_sample_rate,
            max_channels: bounds.max_channels,
        }
    }
}

pub const BAD_FORMAT: u32 = 4;

fn error_code(error: Error) -> u32 {
    match error {
        Error::Truncated => 1,
        Error::BadMagic => 2,
        Error::UnsupportedVersion => 3,
        Error::BadFormat => BAD_FORMAT,
        Error::LimitExceeded => 5,
        Error::BadSamples => 6,
        Error::TrailingBytes => 7,
    }
}

pub fn validate(samples: &[f32], rate: i64, channels: i64, frames: i64, limits: Limits) -> u32 {
    match Payload::validate_samples(rate, channels, frames, samples, limits) {
        Ok(()) => 0,
        Err(error) => error_code(error),
    }
}

#[repr(C)]
pub struct LoomAudioHeader {
    rate: u32,
    channels: u32,
    frames: u32,
    error: u32,
}

impl LoomAudioHeader {
    pub const FAILED: Self = Self {
        rate: 0,
        channels: 0,
        frames: 0,
        error: BAD_FORMAT,
    };

    pub fn read(prefix: &[u8], length: usize, bounds: LoomAudioBounds) -> Self {
        match PcmHeader::parse(prefix, length, bounds.into()) {
            Ok(header) => Self {
                rate: header.rate,
                channels: header.channels.into(),
                frames: header.frames,
                error: 0,
            },
            Err(error) => Self {
                error: error_code(error),
                ..Self::FAILED
            },
        }
    }
}

#[repr(C)]
pub struct LoomAudioResult {
    samples: LoomBridgeAnswer,
    rate: i64,
    channels: i64,
    error: u32,
}

impl LoomAudioResult {
    pub const FAILED: Self = Self {
        samples: FAILED_ANSWER,
        rate: 0,
        channels: 0,
        error: BAD_FORMAT,
    };

    fn refused(error: Error) -> Self {
        Self {
            samples: REFUSED_ANSWER,
            error: error_code(error),
            ..Self::FAILED
        }
    }
}

pub fn decode(input: &[u8], bounds: LoomAudioBounds, wave_only: bool) -> LoomAudioResult {
    let decode = if wave_only { decode_wave } else { decode_file };
    match decode(input, bounds.into()) {
        Ok(payload) => LoomAudioResult {
            rate: payload.rate,
            channels: payload.channels,
            samples: keep(Vec::len, || Some(payload.samples)),
            error: 0,
        },
        Err(error) => LoomAudioResult::refused(error),
    }
}

#[cfg(test)]
mod tests {
    use super::{LoomAudioBounds, LoomAudioProbe};
    use crate::border::{loom_audio_payload_header, loom_audio_validate};

    #[test]
    fn borrowed_samples_check_format_then_limits_then_amplitude() {
        let check = |samples: &[f32], frames, max_payload_bytes| {
            loom_audio_validate(
                samples.as_ptr(),
                samples.len(),
                48000,
                2,
                frames,
                1.0,
                max_payload_bytes,
                8000,
                48000,
                2,
            )
        };
        assert_eq!(check(&[-4.0, 4.0], 1, 24), 0);
        assert_eq!(check(&[], 0, 16), 4);
        assert_eq!(check(&[f32::NAN], 1, 0), 4);
        assert_eq!(check(&[0.0, f32::NAN], 1, 23), 5);
        assert_eq!(check(&[0.0, f32::NAN], 1, 24), 6);
        assert_eq!(check(&[4.0f32.next_up(), 0.0], 1, 24), 6);
        assert_eq!(check(&[0.0, 0.0], i64::MAX, 24), 4);
        for index in 0..10 {
            let mut samples = [0.0; 10];
            samples[index] = f32::NEG_INFINITY;
            assert_eq!(check(&samples, 5, 56), 6);
        }
    }

    #[test]
    fn header_uses_the_encoded_size_without_borrowing_samples() {
        let read = |format, size, max_payload_bytes| {
            let limits = LoomAudioBounds {
                max_file_bytes: 0,
                max_seconds: 1.0,
                max_payload_bytes,
                min_sample_rate: 8000,
                max_sample_rate: 48000,
                max_channels: 2,
            };
            let h = loom_audio_payload_header(
                u32::from_le_bytes(*b"TGA1"),
                u32::from_le_bytes(format),
                48000,
                3,
                size,
                limits,
            );
            (h.rate, h.channels, h.frames, h.error)
        };
        let stereo = [1, 0, 2, 0];
        assert_eq!(read(stereo, 40, 40), (48000, 2, 3, 0));
        assert_eq!(read(stereo, 39, 40), (0, 0, 0, 1));
        assert_eq!(read(stereo, 39, 39), (0, 0, 0, 5));
        assert_eq!(read(stereo, 41, 40), (0, 0, 0, 7));
        assert_eq!(read([2, 0, 2, 1], 39, 39), (0, 0, 0, 3));
        assert_eq!(read([1, 0, 2, 1], 39, 39), (0, 0, 0, 4));
    }

    #[test]
    fn probe_keeps_container_tags_separate_from_executable_prefixes() {
        let cases: &[(&[u8], u8, bool)] = &[
            (b"RIFF\0\0\0\0WAVE", 1, false),
            (b"caff\0\x01\0\0desc", 2, false),
            (b"\0\0\0\x14ftypM4A ", 3, false),
            (b"\xff\xf1\x50\x80\0\0\0\0\0\0\0\0", 4, false),
            (b"RIFF\0\0\0\0WAV", 0, false),
            (b"#!/", 0, false),
            (b"#!sh", 0, true),
            (b"\xfe\xed\xfa\xcfftypM4A ", 3, true),
        ];
        for &(header, kind, executable) in cases {
            let result = LoomAudioProbe::read(header);
            assert_eq!(
                (result.kind, result.executable),
                (kind, executable),
                "{header:?}"
            );
        }
    }
}
