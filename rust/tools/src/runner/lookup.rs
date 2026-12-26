use super::screen::Screen;
use loom_compiler::PropKey;
use loom_runtime::model::Value;
use std::collections::HashMap;

const NONE: u32 = u32::MAX;

#[derive(Default)]
pub(super) struct Lookup {
    revision: Option<u64>,
    names: HashMap<String, usize>,
    children: Vec<u32>,
    siblings: Vec<u32>,
}

impl Lookup {
    pub(super) fn update(&mut self, screen: &Screen<'_>) {
        let revision = screen.runtime.revision();
        if self.revision == Some(revision) {
            return;
        }
        let instances = screen.runtime.instances();
        self.names.clear();
        self.children.clear();
        self.children.resize(instances.len(), NONE);
        self.siblings.clear();
        self.siblings.resize(instances.len(), NONE);
        let values = screen.runtime.values();
        for (i, item) in instances.iter().enumerate().rev() {
            if let Some(parent) = item.parent {
                self.siblings[i] = std::mem::replace(&mut self.children[parent as usize], i as u32);
            }
            if let Some(Value::String(id)) = screen.prop(i, PropKey::Id).map(|p| p.value)
                && let Ok(name) = values.string(id)
            {
                if let Some(existing) = self.names.get_mut(name) {
                    *existing = i
                } else {
                    self.names.insert(name.to_owned(), i);
                }
            }
        }
        self.revision = Some(revision);
    }
    pub(super) fn named(&self, id: &str) -> Option<usize> {
        self.names.get(id).copied()
    }
    pub(super) fn visit(&self, screen: &Screen<'_>, root: usize, mut f: impl FnMut(usize)) {
        let mut next = self.children[root];
        while next != NONE {
            let mut i = next as usize;
            f(i);
            if self.children[i] != NONE {
                next = self.children[i];
                continue;
            }
            while self.siblings[i] == NONE {
                let Some(parent) = screen.parent(i) else {
                    return;
                };
                if parent == root {
                    return;
                }
                i = parent;
            }
            next = self.siblings[i];
        }
    }
}
