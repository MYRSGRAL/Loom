use crate::{FAILED_ANSWER, LoomBridgeAnswer, REFUSED_ANSWER, keep};
use loom_audio_payload::{Container, Error, Limits, decode_file, decode_wave};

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
        error: 4,
    };

    fn refused(error: Error) -> Self {
        Self {
            samples: REFUSED_ANSWER,
            error: match error {
                Error::Truncated => 1,
                Error::BadMagic => 2,
                Error::UnsupportedVersion => 3,
                Error::BadFormat => 4,
                Error::LimitExceeded => 5,
                Error::BadSamples => 6,
                Error::TrailingBytes => 7,
            },
            ..Self::FAILED
        }
    }
}

pub fn decode(input: &[u8], bounds: LoomAudioBounds, wave_only: bool) -> LoomAudioResult {
    let limits = Limits {
        max_file_bytes: bounds.max_file_bytes,
        max_seconds: bounds.max_seconds,
        max_payload_bytes: bounds.max_payload_bytes,
        min_sample_rate: bounds.min_sample_rate,
        max_sample_rate: bounds.max_sample_rate,
        max_channels: bounds.max_channels,
    };
    let decode = if wave_only { decode_wave } else { decode_file };
    match decode(input, limits) {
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
    use super::LoomAudioProbe;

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
