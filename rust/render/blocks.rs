use super::{Error, ShapedText};
use crate::desktop::runtime_render::{MAX_COMMANDS, Revision};
use std::{
    collections::{HashMap, hash_map::Entry},
    hash::Hash,
};

struct Block {
    text: ShapedText,
    stamp: u64,
}

pub struct TextBlocks<K> {
    blocks: HashMap<K, Block>,
    temporary: Vec<ShapedText>,
    revision: Revision,
    frame: u64,
}

impl<K: Hash + Eq> TextBlocks<K> {
    pub fn new(revision: Revision) -> Self {
        Self {
            blocks: HashMap::new(),
            temporary: Vec::new(),
            revision,
            frame: 0,
        }
    }

    pub fn advance(&mut self, revision: Revision) {
        if self.revision == revision {
            return;
        }
        if self.revision.session != revision.session
            || self.revision.resources != revision.resources
        {
            *self = Self::new(revision);
            return;
        }
        self.revision = revision;
        self.temporary.clear();
        self.frame = self.frame.wrapping_add(1);
        if self.frame.is_multiple_of(8) {
            self.blocks.retain(|_, block| {
                let age = self.frame.wrapping_sub(block.stamp);
                age < if block.text.rows > 24 { 8 } else { 128 }
            });
        }
    }

    pub fn prepare(
        &mut self,
        key: Option<K>,
        make: impl FnOnce() -> Result<ShapedText, Error>,
    ) -> Result<&ShapedText, Error> {
        let full = self.blocks.len() + self.temporary.len() >= MAX_COMMANDS;
        let Some(key) = key else {
            if full {
                return Err(Error::Limit);
            }
            let index = self.temporary.len();
            self.temporary.push(make()?);
            return Ok(&self.temporary[index]);
        };
        let block = match self.blocks.entry(key) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                if full {
                    return Err(Error::Limit);
                }
                entry.insert(Block {
                    text: make()?,
                    stamp: self.frame,
                })
            }
        };
        block.stamp = self.frame;
        Ok(&block.text)
    }
}

#[cfg(all(test, feature = "capture"))]
#[test]
fn shaped_blocks_expire_by_row_count_and_bypass_reuse_for_uncached_text() {
    use crate::desktop::{
        runtime_render::{TableRange, resources},
        text,
    };
    text::tests::install_bundled();
    let revision = |display| Revision {
        session: 4,
        display,
        resources: 8,
    };
    let mut blocks = resources::TextBlocks::new(revision(0));
    let shape = |count| {
        let face = resources::Face {
            family: ".SystemUIFont",
            size: 12.,
            weight: 400.,
            flags: 0,
            color: 0xffffffff,
        };
        let bytes = TableRange { start: 0, count: 1 };
        let span = resources::Span {
            face,
            bytes,
            gap: 0.,
            kern: 0.,
        };
        let rows = vec![resources::Row { bytes, cut: None }; count];
        resources::ShapedText::prepare("A", face, &[span], &rows)
    };
    let first = blocks.prepare(Some(1), || shape(24)).unwrap().handle();
    let large = blocks.prepare(Some(2), || shape(25)).unwrap().handle();
    let temporary = blocks.prepare(None, || shape(1)).unwrap().handle();
    let other = blocks.prepare(None, || shape(1)).unwrap().handle();
    assert_ne!(temporary, other);
    for _ in 0..10000 {
        blocks.advance(revision(0));
    }
    assert!(text::batch::has_line(temporary, 0));
    for i in 1..8 {
        blocks.advance(revision(i));
    }
    assert!(text::batch::has_line(large, 24));
    assert!(!text::batch::has_line(temporary, 0));
    assert!(!text::batch::has_line(other, 0));
    blocks.advance(revision(8));
    assert!(!text::batch::has_line(large, 0));
    for i in 9..128 {
        blocks.advance(revision(i));
    }
    assert!(text::batch::has_line(first, 23));
    blocks.advance(revision(128));
    assert!(!text::batch::has_line(first, 0));
    let active = blocks.prepare(Some(1), || shape(25)).unwrap().handle();
    for i in 129..136 {
        blocks.advance(revision(i));
    }
    assert_eq!(
        blocks.prepare(Some(1), || panic!()).unwrap().handle(),
        active
    );
    blocks.advance(revision(136));
    assert!(text::batch::has_line(active, 0));
    blocks.advance(Revision {
        session: 5,
        ..revision(136)
    });
    assert!(!text::batch::has_line(active, 0));
    assert!(matches!(
        blocks.prepare(Some(1), || Err(Error::Geometry)),
        Err(Error::Geometry)
    ));
    let rebound = blocks.prepare(Some(1), || shape(1)).unwrap().handle();
    blocks.advance(Revision {
        session: 5,
        resources: 9,
        ..revision(136)
    });
    assert!(!text::batch::has_line(rebound, 0));
}
