use crate::model::Value::{self, *};
use crate::values::{Error, Result, STATE_BYTES, Values};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Forms(BTreeMap<std::string::String, std::string::String>);
impl Forms {
    pub(crate) fn new(
        pairs: impl IntoIterator<Item = (std::string::String, std::string::String)>,
    ) -> Result<Self> {
        let mut forms = BTreeMap::new();
        let mut remaining = STATE_BYTES;
        for (source, canonical) in pairs {
            remaining = remaining
                .checked_sub(source.len() + canonical.len() + 2 * size_of::<std::string::String>())
                .ok_or(Error::Limit("Unicode forms"))?;
            if forms.insert(source, canonical).is_some() {
                return Err(Error::InvalidReference);
            }
        }
        Ok(Self(forms))
    }
    pub(crate) fn key<'a>(&'a self, s: &'a str) -> Result<&'a str> {
        if s.is_ascii() {
            Ok(s)
        } else {
            self.0
                .get(s)
                .map(|s| s.as_str())
                .ok_or(Error::Unsupported("canonical string forms"))
        }
    }
    fn same(&self, a: &str, b: &str) -> Result<bool> {
        Ok(a == b || self.key(a)? == self.key(b)?)
    }
    pub(crate) fn equal(&self, v: Values<'_>, a: Value, b: Value) -> Result<bool> {
        self.value(v, a, b, true, &mut (1 << 20), 0)
    }
    fn value(
        &self,
        v: Values<'_>,
        a: Value,
        b: Value,
        numeric: bool,
        left: &mut usize,
        depth: usize,
    ) -> Result<bool> {
        if depth > 128 || *left == 0 {
            return Err(Error::Limit("comparison"));
        }
        *left -= 1;
        let (xs, ys) = match (a, b) {
            (String(a), String(b)) => return self.same(v.string(a)?, v.string(b)?),
            (List(a), List(b)) => (v.list(a)?, v.list(b)?),
            (Record(a), Record(b)) => {
                let (ak, av) = v.record(a)?;
                let (bk, bv) = v.record(b)?;
                if ak.len() != bk.len() {
                    return Ok(false);
                }
                for (&x, &y) in ak.iter().zip(bk) {
                    if !self.same(v.string(x)?, v.string(y)?)? {
                        return Ok(false);
                    }
                }
                (av, bv)
            }
            (Spans(x), Spans(y)) => {
                if x == y {
                    return Ok(true);
                }
                let (x, y) = (v.spans(x)?, v.spans(y)?);
                if x.plain != y.plain
                    || x.runs.len() != y.runs.len()
                    || !self.same(v.string(x.text)?, v.string(y.text)?)?
                {
                    return Ok(false);
                }
                for (a, b) in x.runs.iter().zip(y.runs) {
                    if (a.location, a.length) != (b.location, b.length)
                        || !v.equal(
                            v.lookup(a.attributes, "link")?,
                            v.lookup(b.attributes, "link")?,
                        )?
                        || !self.value(v, a.attributes, b.attributes, false, left, depth + 1)?
                    {
                        return Ok(false);
                    }
                }
                return Ok(true);
            }
            (Int(_), Double(_)) | (Double(_), Int(_)) if numeric => return v.equal(a, b),
            _ => return Ok(a == b),
        };
        if xs.len() != ys.len() {
            return Ok(false);
        }
        for (&x, &y) in xs.iter().zip(ys) {
            if !self.value(v, x, y, false, left, depth + 1)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
