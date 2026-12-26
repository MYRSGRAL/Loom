use super::*;
use crate::document::Instruction;
use std::collections::HashSet;

impl Session<'_> {
    pub fn slot_revision(&self, id: SlotId) -> Option<u64> {
        self.slot_revisions.get(id.0 as usize).copied()
    }

    pub fn row_facts_revision(&self, id: InstanceId) -> Result<u64> {
        let list = self.frame.lists.get(&id).ok_or(Error::InvalidReference)?;
        let mut revision = self.environment_revision;
        let mut expressions = Vec::new();
        let mut seen = HashSet::new();
        let mut ancestors = Some(list.instance);
        let mut nodes = Vec::new();
        let mut budget = Budget::frame();
        while let Some(index) = ancestors {
            let i = &self.frame.instances[index as usize];
            ancestors = i.parent;
            if matches!(i.kind, 16 | 28) {
                nodes.push(i.node);
            }
        }
        while let Some(index) = nodes.pop() {
            let node = self
                .document
                .tree
                .node(index)
                .ok_or(Error::InvalidReference)?;
            let properties = node
                .properties
                .slice(&self.document.tree.properties)
                .ok_or(Error::InvalidReference)?;
            budget.charge(1 + properties.len())?;
            for prop in properties {
                if node.kind != 28 && !matches!(prop.key, 38 | 39 | 40 | 136 | 198 | 290) {
                    continue;
                }
                match prop.value {
                    PropertyValue::Binding(slot) => {
                        revision =
                            revision.max(self.slot_revision(slot).ok_or(Error::InvalidReference)?)
                    }
                    PropertyValue::Expression(expr) => expressions.push(expr),
                    _ => (),
                }
            }
            if index == self.frame.instances[list.instance as usize].node
                || matches!(node.kind, 15 | 19 | 28)
            {
                let children = node
                    .children
                    .slice(&self.document.tree.children)
                    .ok_or(Error::InvalidReference)?;
                nodes.extend_from_slice(children);
            }
        }
        let program = &self.document.program;
        while let Some(expr) = expressions.pop() {
            if !seen.insert(expr) {
                continue;
            }
            let code = program
                .expressions
                .get(expr.0 as usize)
                .and_then(|range| range.slice(&program.instructions))
                .ok_or(Error::InvalidReference)?;
            budget.charge(1 + code.len())?;
            for op in code {
                match *op {
                    Instruction::Slot(slot) => {
                        revision =
                            revision.max(self.slot_revision(slot).ok_or(Error::InvalidReference)?)
                    }
                    Instruction::Apply(expr, _) | Instruction::Each(_, expr, _) => {
                        expressions.push(expr)
                    }
                    Instruction::Host(_, _) => return Ok(self.revision()),
                    _ => (),
                }
            }
        }
        Ok(revision)
    }
}
