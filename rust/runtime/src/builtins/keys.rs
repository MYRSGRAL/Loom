use crate::binary::Constants;
use crate::model::Value::{self, Null, String};
use crate::values::{Arena, Error, Result, STRING_BYTES, Values};

fn modifier(c: char) -> u8 {
    match c {
        '⌘' | '⌃' => 1,
        '⌥' => 2,
        '⇧' => 4,
        _ => 0,
    }
}

pub(crate) fn label(
    c: &Constants<'_>,
    arena: &mut Arena,
    input: Value,
    apple: bool,
) -> Result<Value> {
    let String(id) = input else {
        return Ok(Null);
    };
    let text = Values {
        constants: c,
        arena,
    }
    .string(id)?;
    if apple
        || !text.chars().any(|c| {
            modifier(c) != 0
                || matches!(
                    c,
                    '↩' | '⌤'
                        | '⌫'
                        | '⌦'
                        | '⎋'
                        | '⇥'
                        | '⎵'
                        | '⇪'
                        | '⇞'
                        | '⇟'
                        | '↖'
                        | '↘'
                )
        })
    {
        return Ok(input);
    }
    if text
        .chars()
        .any(|c| !c.is_ascii() && !matches!(c, '←'..='⏿'))
    {
        return Err(Error::Unsupported("shortcut character boundaries"));
    }
    let mut chars = text.chars().peekable();
    let mut out = std::string::String::with_capacity(text.len());
    while let Some(ch) = chars.next() {
        let mut flags = modifier(ch);
        if flags == 0 {
            let key = match ch {
                '↩' | '⌤' => "Enter",
                '⌫' => "Backspace",
                '⌦' => "Delete",
                '⎋' => "Esc",
                '⇥' => "Tab",
                '⎵' => "Space",
                '⇪' => "Caps Lock",
                '⇞' => "Page Up",
                '⇟' => "Page Down",
                '↖' => "Home",
                '↘' => "End",
                _ => {
                    out.push(ch);
                    continue;
                }
            };
            out.push_str(key);
        } else {
            while let Some(&next) = chars.peek() {
                if modifier(next) == 0 {
                    break;
                }
                flags |= modifier(next);
                chars.next();
            }
            let mut first = true;
            for (flag, key) in [(1, "Ctrl"), (2, "Alt"), (4, "Shift")] {
                if flags & flag == 0 {
                    continue;
                }
                if !first {
                    out.push('+');
                }
                first = false;
                out.push_str(key);
            }
            let mut rest = chars.clone();
            if let Some(key) = rest.next() {
                let second = rest.next();
                if !key.is_whitespace()
                    && (key != '+' || second.is_none())
                    && (key != ',' || !second.is_some_and(char::is_whitespace))
                {
                    out.push('+');
                }
            }
        }
        if out.len() > STRING_BYTES {
            return Ok(Null);
        }
    }
    if out == text {
        return Ok(input);
    }
    arena.string(out)
}
