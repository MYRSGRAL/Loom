use super::role::Role;
use super::trim;

#[derive(Default)]
pub struct Content {
    pub parts: Vec<String>,
    pub help: String,
    pub state: Option<(Role, bool)>,
}

impl Content {
    pub fn named(&mut self, label: String) -> (String, Vec<String>) {
        if !label.is_empty() {
            return (label, Vec::new());
        }
        let mut parts = std::mem::take(&mut self.parts);
        if parts.is_empty() {
            return (String::new(), parts);
        }
        let details = parts.split_off(1);
        (parts.pop().unwrap_or_default(), details)
    }
}

pub fn is_chevron(c: char) -> bool {
    matches!(c, '>' | '›' | '→' | '❯')
}

pub fn trimmed(text: &str) -> String {
    let mut left = trim(text);
    while let Some(last) = left.chars().next_back()
        && is_chevron(last)
        && left.len() > last.len_utf8()
    {
        left = trim(&left[..left.len() - last.len_utf8()]);
    }
    left.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trailing_chevron_is_not_spoken() {
        for (text, want) in [
            (" Privacy › ", "Privacy"),
            ("Next > >", "Next"),
            (">", ">"),
            ("a > b", "a > b"),
            ("\u{200b} x \n", "x"),
        ] {
            assert_eq!(trimmed(text), want);
        }
    }
}
