use super::{
    characters::{Characters, Clusters},
    field::FieldError,
};

#[derive(Default, Debug)]
pub struct CodeEntry {
    digits: Vec<Option<u8>>,
    pub focused: Option<usize>,
    incoming: Vec<u8>,
    changed: Vec<usize>,
}

fn digits<'a>(
    rules: &'a impl Characters,
    text: &'a str,
) -> Result<impl Iterator<Item = u8> + 'a, FieldError> {
    Ok(Clusters::new(rules, text)?.filter_map(|(_, g)| g.decimal.filter(|d| *d < 10)))
}

impl CodeEntry {
    pub fn sanitized(
        rules: &impl Characters,
        text: &str,
        limit: usize,
    ) -> Result<String, FieldError> {
        Ok(digits(rules, text)?
            .take(limit)
            .map(|d| char::from(b'0' + d))
            .collect())
    }
    pub fn cells(&self) -> &[Option<u8>] {
        &self.digits
    }
    pub fn code(&self) -> String {
        self.digits
            .iter()
            .flatten()
            .map(|d| char::from(b'0' + *d))
            .collect()
    }
    pub fn first_empty(&self) -> Option<usize> {
        self.digits.iter().position(Option::is_none)
    }
    pub fn complete(&self) -> bool {
        !self.digits.is_empty() && self.first_empty().is_none()
    }
    pub fn resting_focus(&self) -> usize {
        self.first_empty()
            .unwrap_or_else(|| self.digits.len().saturating_sub(1))
    }
    pub fn caret(&self) -> usize {
        self.digits
            .iter()
            .take(self.focused.unwrap_or_else(|| self.resting_focus()))
            .flatten()
            .count()
    }
    pub fn cell(&self, offset: usize) -> usize {
        if let Some(i) = self.focused
            && offset == self.caret()
        {
            return i;
        }
        self.digits
            .iter()
            .enumerate()
            .filter_map(|(i, d)| d.map(|_| i))
            .nth(offset)
            .unwrap_or_else(|| self.resting_focus())
    }
    pub fn resize(&mut self, count: i32) -> Result<(), FieldError> {
        let len = count.max(0) as usize;
        if len > crate::values::COLLECTION_LIMIT {
            return Err(FieldError::InvalidRange);
        }
        self.digits.resize(len, None);
        if self.focused.is_some_and(|i| i >= len) {
            self.focused = len.checked_sub(1);
        }
        Ok(())
    }
    pub fn set(&mut self, digit: Option<u8>, at: usize) -> bool {
        let Some(cell) = self.digits.get_mut(at) else {
            return false;
        };
        if *cell == digit || digit.is_some_and(|d| d > 9) {
            return false;
        }
        *cell = digit;
        true
    }
    pub fn show(&mut self, rules: &impl Characters, text: &str) -> Result<&[usize], FieldError> {
        self.incoming.clear();
        self.changed.clear();
        self.incoming
            .extend(digits(rules, text)?.take(self.digits.len()));
        if !self.incoming.iter().eq(self.digits.iter().flatten()) {
            for (i, cell) in self.digits.iter_mut().enumerate() {
                let next = self.incoming.get(i).copied();
                if *cell != next {
                    *cell = next;
                    self.changed.push(i);
                }
            }
            if self.focused.is_some() {
                self.focused = Some(self.resting_focus())
            }
        }
        Ok(&self.changed)
    }
    pub fn advance(&self, from: usize) -> (Option<usize>, bool) {
        if from < self.digits.len().saturating_sub(1) {
            return (Some(from + 1), false);
        }
        (
            self.first_empty(),
            self.complete() && from == self.digits.len() - 1,
        )
    }
    pub fn move_focus(&self, right: bool) -> Option<(usize, bool)> {
        let last = self.digits.len().checked_sub(1)?;
        let i = self.focused.unwrap_or(0);
        if right {
            Some((
                if i < last { i + 1 } else { 0 },
                i == last && self.complete(),
            ))
        } else {
            Some((i.checked_sub(1).unwrap_or(last), false))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{characters::AsciiCharacters, field::Grapheme};
    use std::borrow::Cow;

    fn entry(code: &str, focus: Option<usize>) -> CodeEntry {
        let mut entry = CodeEntry::default();
        entry.resize(5).unwrap();
        for (i, d) in code.chars().enumerate() {
            entry.set(d.to_digit(10).map(|d| d as u8), i);
        }
        entry.focused = focus;
        entry
    }
    struct Numerals;
    impl Characters for Numerals {
        fn non_ascii(&self, text: &str) -> Option<Cow<'_, [Grapheme]>> {
            Some(Cow::Owned(
                text.chars()
                    .map(|ch| Grapheme {
                        bytes: ch.len_utf8(),
                        number: ch.is_numeric(),
                        decimal: match ch {
                            '１' => Some(1),
                            '٢' => Some(2),
                            '٣' | '۳' => Some(3),
                            '४' => Some(4),
                            _ => ch.to_digit(10).map(|d| d as u8),
                        },
                        ..Default::default()
                    })
                    .collect(),
            ))
        }
    }
    #[test]
    fn joins_filled_cells() {
        assert_eq!(entry("98", None).code(), "98");
        let e = entry("9 8", None);
        assert_eq!(e.code(), "98");
        assert_eq!(e.first_empty(), Some(1));
        assert!(!entry("1234", None).complete());
        assert!(entry("12345", None).complete());
        assert!(!CodeEntry::default().complete());
        assert_eq!(
            CodeEntry::sanitized(&Numerals, "+7 (9٣)-x", 9).unwrap(),
            "793"
        );
    }
    #[test]
    fn only_decimal_numerals_fill_cells() {
        for (text, expected) in [("十1百2万3", "123"), ("⑩Ⅻ²①4", "4"), ("１٢۳४5", "12345")]
        {
            assert_eq!(CodeEntry::sanitized(&Numerals, text, 10).unwrap(), expected);
        }
    }
    #[test]
    fn resizing_keeps_digits_and_focus_in_range() {
        let mut e = entry("12345", Some(4));
        e.resize(3).unwrap();
        assert_eq!(e.code(), "123");
        assert_eq!(e.focused, Some(2));
        e.resize(6).unwrap();
        assert_eq!(e.cells(), [Some(1), Some(2), Some(3), None, None, None]);
        assert_eq!(e.focused, Some(2));
    }
    #[test]
    fn only_changes_are_reported() {
        let mut e = entry("12", None);
        assert!(!e.set(Some(1), 0));
        assert!(e.set(Some(4), 0));
        assert!(e.set(None, 0));
        assert!(!e.set(None, 0));
        assert!(!e.set(Some(3), 5));
        assert_eq!(e.code(), "2");
    }
    #[test]
    fn rests_on_first_empty_cell() {
        assert_eq!(entry("12", None).resting_focus(), 2);
        assert_eq!(entry("12345", None).resting_focus(), 4);
        assert_eq!(CodeEntry::default().resting_focus(), 0);
    }
    #[test]
    fn typing_advances_and_last_digit_submits() {
        for (code, i, focus, submit) in [
            ("1", 0, Some(1), false),
            ("12345", 2, Some(3), false),
            ("12345", 4, None, true),
            ("1 345", 4, Some(1), false),
            ("12345", 6, None, false),
        ] {
            assert_eq!(entry(code, None).advance(i), (focus, submit));
        }
    }
    #[test]
    fn arrows_wrap_and_submit_only_to_the_right() {
        for (code, at, right, i, submit) in [
            ("12", Some(1), true, 2, false),
            ("12", Some(4), true, 0, false),
            ("12345", Some(4), true, 0, true),
            ("12345", Some(3), true, 4, false),
            ("12345", Some(0), false, 4, false),
            ("12345", Some(4), false, 3, false),
            ("12", None, true, 1, false),
        ] {
            assert_eq!(entry(code, at).move_focus(right), Some((i, submit)));
        }
        assert_eq!(CodeEntry::default().move_focus(true), None);
    }
    #[test]
    fn nonpositive_size_clears_focus() {
        let mut e = entry("7", Some(2));
        for (before, size) in [(4, 0), (3, -5)] {
            e.resize(before).unwrap();
            e.focused = Some(2);
            e.resize(size).unwrap();
            assert!(e.cells().is_empty());
            assert_eq!(e.focused, None);
        }
    }
    #[test]
    fn unchanged_code_preserves_focus_and_holes() {
        let mut e = entry("", Some(3));
        e.resize(4).unwrap();
        assert_eq!(e.show(&AsciiCharacters, "12").unwrap(), [0, 1]);
        assert_eq!(e.code(), "12");
        assert_eq!(e.focused, Some(2));
        e.focused = Some(3);
        assert!(e.show(&AsciiCharacters, "1-2").unwrap().is_empty());
        assert_eq!(e.focused, Some(3));
        assert_eq!(e.caret(), 2);
        assert_eq!(e.cell(2), 3);
        assert_eq!(e.cell(0), 0);
        assert_eq!(e.cell(1), 1);
        assert_eq!(
            CodeEntry::sanitized(&AsciiCharacters, "a1b2c3d4e5", 4).unwrap(),
            "1234"
        );
        let mut e = entry("1 2", Some(4));
        assert!(e.show(&AsciiCharacters, "12").unwrap().is_empty());
        assert_eq!(e.cell(1), 2);
    }
}
