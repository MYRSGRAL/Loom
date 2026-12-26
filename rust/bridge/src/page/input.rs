use loom_runtime::session::Input;
use std::ops::Range;

const MAX_NODES: usize = 262_144;
const MAX_DEPTH: usize = 64;

enum Node<'a> {
    Value(Input<'a>),
    List(Range<usize>),
    Record(Range<usize>, Vec<&'a str>),
}

struct Reader<'a> {
    data: &'a [u8],
    levels: Vec<Vec<Node<'a>>>,
    left: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (item, rest) = self.data.split_at_checked(n)?;
        self.data = rest;
        Some(item)
    }

    fn count(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize)
    }

    fn text(&mut self) -> Option<&'a str> {
        let n = self.count()?;
        (n <= 1 << 20).then_some(())?;
        std::str::from_utf8(self.take(n)?).ok()
    }

    fn node(&mut self, level: usize) -> Option<()> {
        self.left = self.left.checked_sub(1)?;
        if level >= MAX_DEPTH {
            return None;
        }
        if self.levels.len() == level {
            self.levels.push(Vec::new());
        }
        let tag = *self.take(1)?.first()?;
        let node = match tag {
            0 => Node::Value(Input::Null),
            1 | 2 => Node::Value(Input::Bool(tag == 2)),
            3 => Node::Value(Input::Int(i64::from_le_bytes(
                self.take(8)?.try_into().ok()?,
            ))),
            4 => Node::Value(Input::Double(f64::from_le_bytes(
                self.take(8)?.try_into().ok()?,
            ))),
            5 => Node::Value(Input::Text(self.text()?)),
            6 | 7 => {
                let n = self.count()?;
                if n > self.left || n > self.data.len() {
                    return None;
                }
                let start = self.levels.get(level + 1).map_or(0, Vec::len);
                let range = start..start.checked_add(n)?;
                let mut names = Vec::new();
                for _ in 0..n {
                    if tag == 7 {
                        names.push(self.text()?);
                    }
                    self.node(level + 1)?;
                }
                if tag == 6 {
                    Node::List(range)
                } else {
                    Node::Record(range, names)
                }
            }
            _ => return None,
        };
        self.levels[level].push(node);
        Some(())
    }
}

fn visit<T>(
    levels: &[Vec<Node<'_>>],
    children: &[Input<'_>],
    work: impl FnOnce(Input<'_>) -> Option<T>,
) -> Option<T> {
    let Some((level, rest)) = levels.split_last() else {
        return work(*children.first()?);
    };
    let records: Vec<_> = level
        .iter()
        .filter_map(|node| match node {
            Node::Record(range, keys) => Some(children.get(range.clone()).map(|values| {
                keys.iter()
                    .copied()
                    .zip(values.iter().copied())
                    .collect::<Vec<_>>()
            })),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let mut records = records.iter();
    let mut values = Vec::with_capacity(level.len());
    for node in level {
        values.push(match node {
            Node::Value(value) => *value,
            Node::List(range) => Input::List(children.get(range.clone())?),
            Node::Record(..) => Input::Record(records.next()?),
        });
    }
    visit(rest, &values, work)
}

pub(super) fn packet<T>(bytes: &[u8], work: impl FnOnce(Input<'_>) -> Option<T>) -> Option<T> {
    if bytes.len() > 16 << 20 {
        return None;
    }
    let mut reader = Reader {
        data: bytes.strip_prefix(b"LPI1")?,
        levels: Vec::new(),
        left: MAX_NODES,
    };
    reader.node(0)?;
    if !reader.data.is_empty() {
        return None;
    }
    visit(&reader.levels, &[], work)
}

pub(super) fn list(value: Input<'_>) -> Option<&[Input<'_>]> {
    match value {
        Input::List(items) => Some(items),
        _ => None,
    }
}

pub(super) fn number(value: Input<'_>) -> Option<f64> {
    match value {
        Input::Int(n) => Some(n as f64),
        Input::Double(n) => Some(n),
        _ => None,
    }
}

pub(super) fn integer<T: TryFrom<i64>>(value: Input<'_>) -> Option<T> {
    match value {
        Input::Int(n) => n.try_into().ok(),
        _ => None,
    }
}

pub(super) fn text(value: Input<'_>) -> Option<&str> {
    match value {
        Input::Text(s) => Some(s),
        _ => None,
    }
}
