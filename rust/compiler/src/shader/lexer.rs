use super::{Location, Result};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Kind<'a> {
    Ident(&'a str),
    Symbol(&'a str),
    Int(u32, bool),
    Float(f64),
    End,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Token<'a> {
    pub kind: Kind<'a>,
    pub loc: Location,
}

fn ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn int_suffix(bytes: &[u8], i: &mut usize, value: u32, loc: Location) -> Result<Kind<'static>> {
    let unsigned = matches!(bytes.get(*i), Some(b'u' | b'U'));
    *i += usize::from(unsigned);
    if bytes.get(*i).is_some_and(|&b| ident(b)) {
        return Err(loc.error("unexpected suffix on an integer literal"));
    }
    Ok(Kind::Int(value, unsigned))
}

fn number(s: &str, i: &mut usize, loc: Location) -> Result<Kind<'static>> {
    let start = *i;
    let bytes = s.as_bytes();
    if bytes[start] == b'0' && matches!(bytes.get(start + 1), Some(b'x' | b'X')) {
        *i += 2;
        let mut value = 0u32;
        while let Some(digit) = bytes.get(*i).and_then(|&b| char::from(b).to_digit(16)) {
            value = value.checked_mul(16).ok_or_else(|| loc.error("integer literal is out of range"))? | digit;
            *i += 1;
        }
        if *i == start + 2 {
            return Err(loc.error("expected hexadecimal digits"));
        }
        return int_suffix(bytes, i, value, loc);
    }
    let digits = |i: &mut usize| {
        while bytes.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
    };
    digits(i);
    let mut float = false;
    if bytes.get(*i) == Some(&b'.') {
        float = true;
        *i += 1;
        digits(i);
    }
    if matches!(bytes.get(*i), Some(b'e' | b'E')) {
        float = true;
        *i += 1;
        if matches!(bytes.get(*i), Some(b'+' | b'-')) {
            *i += 1;
        }
        let exp = *i;
        digits(i);
        if *i == exp {
            return Err(loc.error("expected exponent digits"));
        }
    }
    let text = &s[start..*i];
    if text.len() > 48 {
        return Err(loc.error("number literal is too long"));
    }
    if matches!(bytes.get(*i), Some(b'f' | b'F' | b'h' | b'H')) {
        float = true;
        *i += 1;
    }
    if float {
        let value = text
            .parse::<f64>()
            .ok()
            .filter(|v| *v <= f64::from(f32::MAX))
            .ok_or_else(|| loc.error(format!("float literal {text} is out of range")))?;
        if bytes.get(*i).is_some_and(|&b| ident(b)) {
            return Err(loc.error(format!("unexpected suffix on number {text}")));
        }
        Ok(Kind::Float(value))
    } else {
        let value = text
            .parse::<u32>()
            .ok()
            .filter(|_| text.len() <= 10)
            .ok_or_else(|| loc.error(format!("integer literal {text} is out of range")))?;
        int_suffix(bytes, i, value, loc)
    }
}

pub(super) fn tokens(s: &str) -> Result<Vec<Token<'_>>> {
    const SYMBOLS: &[&str] = &[
        "<<=", ">>=", "&&", "||", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "++", "--",
        "<<", ">>",
    ];
    let bytes = s.as_bytes();
    let (mut i, mut line, mut first) = (0, 1, 0);
    let location = |i: usize, line: u32, first: usize| Location { line, column: (i - first + 1) as u32 };
    if s.len() > 262144 {
        return Err(location(i, line, first).error("a shader is at most 256 KB of source"));
    }
    let mut out = Vec::new();
    while i < bytes.len() {
        let loc = location(i, line, first);
        let start = i;
        let b = bytes[i];
        let kind = match b {
            b'\n' => {
                line += 1;
                i += 1;
                first = i;
                continue;
            }
            b' ' | b'\t' | b'\r' | 11 | 12 => {
                i += 1;
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                loop {
                    if i == bytes.len() {
                        return Err(location(i, line, first).error("unterminated comment"));
                    }
                    if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        i += 2;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        line += 1;
                        first = i + 1;
                    }
                    i += 1;
                }
                continue;
            }
            b'#' => return Err(loc.error("preprocessor lines (#include, #define, …) are not part of Loom shaders")),
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while i < bytes.len() && ident(bytes[i]) {
                    i += 1;
                }
                if i - start > 64 {
                    return Err(location(i, line, first).error("identifiers are at most 64 characters"));
                }
                Kind::Ident(&s[start..i])
            }
            _ if b.is_ascii_digit() || (b == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) => {
                number(s, &mut i, loc)?
            }
            _ if b"(){}[];,.?:=<>+-*/%!~&|^".contains(&b) => {
                i += SYMBOLS.iter().find(|sym| bytes[start..].starts_with(sym.as_bytes())).map_or(1, |sym| sym.len());
                Kind::Symbol(&s[start..i])
            }
            32..=127 => return Err(loc.error(format!("unexpected character {}", char::from(b)))),
            _ => return Err(loc.error("unexpected character")),
        };
        out.push(Token { kind, loc });
        if out.len() > 65536 {
            return Err(location(i, line, first).error("a shader has at most 65536 tokens"));
        }
    }
    out.push(Token { kind: Kind::End, loc: location(i, line, first) });
    Ok(out)
}
