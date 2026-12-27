use crate::model::Value;
use crate::values::Values;

const LARGEST: i64 = 1 << 53;
const CHECKS: [i64; 12] = [
    1000,
    10_000,
    100_000,
    1_000_000,
    12,
    999,
    1234,
    98_765,
    123_456,
    7_654_321,
    12_345_678_901,
    LARGEST,
];

pub struct LocaleInteger {
    digits: [[u8; 4]; 10],
    width: usize,
    minus: String,
    separator: String,
    first: usize,
    next: usize,
    grouped: usize,
}

impl LocaleInteger {
    pub fn samples() -> impl Iterator<Item = i64> {
        (0..10)
            .chain([-1])
            .chain(CHECKS.into_iter().flat_map(|n| [n, -n]))
    }

    pub fn new(first: usize, further: usize, separator: &str, samples: &[&str]) -> Option<Self> {
        if samples.len() != 11 + CHECKS.len() * 2 {
            return None;
        }
        let mut digits = [[0; 4]; 10];
        let width = samples[0].len();
        for (digit, text) in digits.iter_mut().zip(samples) {
            if text.len() != width || text.chars().count() != 1 {
                return None;
            }
            digit[..width].copy_from_slice(text.as_bytes());
        }
        let minus = samples[10].strip_suffix(samples[1])?;
        if minus.len() > 32 || separator.len() > 8 {
            return None;
        }
        let grouped = (0..4)
            .find(|&i| {
                first > 0 && !separator.is_empty() && samples[11 + 2 * i].contains(separator)
            })
            .map_or(usize::MAX, |i| 4 + i);
        let format = Self {
            digits,
            width,
            minus: minus.to_owned(),
            separator: separator.to_owned(),
            first,
            next: if further == 0 { first } else { further },
            grouped,
        };
        let mut buffer = [0; 256];
        for (value, expected) in Self::samples().zip(samples).skip(11) {
            if format.text(Value::Int(value), &mut buffer)? != *expected {
                return None;
            }
        }
        Some(format)
    }

    pub fn library_number(values: Values<'_>, value: Value) -> Option<i64> {
        if let Value::Int(integer) = value {
            return (integer.unsigned_abs() < 1_000_000_000_000_000_000).then_some(integer);
        }
        values
            .double(value)
            .filter(|number| number.abs() < 1e18)
            .map(|number| number.round() as i64)
    }

    pub fn text<'a>(&self, value: Value, buffer: &'a mut [u8; 256]) -> Option<&'a str> {
        let number = match value {
            Value::Int(i) if i.unsigned_abs() <= LARGEST as u64 => i,
            Value::Double(d)
                if d.abs() <= LARGEST as f64
                    && d.fract() == 0.0
                    && d.to_bits() != (-0.0f64).to_bits() =>
            {
                d as i64
            }
            _ => return None,
        };
        let mut rest = number.unsigned_abs();
        let count = rest.checked_ilog10().unwrap_or(0) as usize + 1;
        let mut end = buffer.len();
        for place in 0..count {
            if count >= self.grouped
                && place >= self.first
                && (place - self.first).is_multiple_of(self.next)
            {
                end -= self.separator.len();
                buffer[end..end + self.separator.len()].copy_from_slice(self.separator.as_bytes());
            }
            end -= self.width;
            buffer[end..end + self.width]
                .copy_from_slice(&self.digits[(rest % 10) as usize][..self.width]);
            rest /= 10;
        }
        if number < 0 {
            end -= self.minus.len();
            buffer[end..end + self.minus.len()].copy_from_slice(self.minus.as_bytes());
        }
        std::str::from_utf8(&buffer[end..]).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [i64; 16] = [
        0,
        1,
        9,
        10,
        99,
        100,
        999,
        1000,
        1001,
        9999,
        10_000,
        99_999,
        100_000,
        1_234_567,
        98_765_432_109,
        LARGEST,
    ];

    fn check(line: &str) {
        let fields: Vec<_> = line.split('\t').collect();
        let n = LocaleInteger::samples().count();
        assert_eq!(fields.len(), 5 + n + 2 * SIZES.len(), "{}", fields[0]);
        let format = LocaleInteger::new(
            fields[1].parse().unwrap(),
            fields[2].parse().unwrap(),
            fields[3],
            &fields[5..5 + n],
        );
        assert_eq!(format.is_some(), fields[4] == "1", "{}", fields[0]);
        if let Some(format) = format {
            for (number, expected) in SIZES
                .into_iter()
                .chain(SIZES.map(|n| -n))
                .zip(&fields[5 + n..])
            {
                for input in [Value::Int(number), Value::Double(number as f64)] {
                    assert_eq!(
                        format.text(input, &mut [0; 256]),
                        Some(*expected),
                        "{} {number}",
                        fields[0]
                    );
                }
            }
            for input in [
                Value::Int(i64::MIN),
                Value::Int(LARGEST + 1),
                Value::Double(-0.0),
                Value::Double(0.5),
                Value::Double(1e16),
                Value::Double(f64::NAN),
                Value::Null,
                Value::String(crate::model::StringId(0)),
            ] {
                assert_eq!(format.text(input, &mut [0; 256]), None);
            }
        }
    }

    #[test]
    fn locale_integer_text_matches_foundation() {
        let corpus = include_str!("locale-integers.tsv");
        for row in corpus.lines() {
            check(row);
        }
        if let Some(path) = std::env::var_os("LOOM_INTEGER_CORPUS") {
            for row in std::fs::read_to_string(path).unwrap().lines() {
                check(row);
            }
        }
    }
}
