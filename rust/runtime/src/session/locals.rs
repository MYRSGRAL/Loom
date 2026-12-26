use super::*;
use crate::document::Instruction;

#[derive(Clone, Copy)]
struct Read {
    instance: u32,
    property: usize,
    expression: ExprId,
    local: usize,
}

pub(super) struct Plan {
    pub owner: u32,
    captures: Vec<usize>,
    reads: Vec<Read>,
}

pub(super) struct Update {
    value: Value,
    properties: Vec<(u32, usize, Value)>,
}

impl Plan {
    fn build(turn: &mut Turn<'_, '_>, owner: u32) -> Result<Option<Self>> {
        let state = &turn.state;
        let doc = turn.doc;
        let source = &state.instances[owner as usize];
        let position = doc
            .tree
            .node(source.node)
            .ok_or(Error::InvalidReference)?
            .locals;
        let mut plan = Self {
            owner,
            captures: Vec::new(),
            reads: Vec::new(),
        };
        for (index, item) in state.instances.iter().enumerate().skip(owner as usize + 1) {
            if item.parent.is_none_or(|p| p < owner) {
                break;
            }
            if item.locals.count <= u32::from(position) {
                return Ok(None);
            }
            turn.budget.charge(1)?;
            let local = item.locals.start as usize + position as usize;
            plan.captures.push(local);
            if item.properties.count == 0 {
                continue;
            }
            let node = doc.tree.node(item.node).ok_or(Error::InvalidReference)?;
            if matches!(node.kind, 16 | 28) && node.locals <= position {
                return Ok(None);
            }
            let props = node
                .properties
                .slice(&doc.tree.properties)
                .ok_or(Error::InvalidReference)?;
            for (offset, p) in props.iter().enumerate() {
                let PropertyValue::Expression(expression) = p.value else {
                    continue;
                };
                let code = doc
                    .program
                    .expressions
                    .get(expression.0 as usize)
                    .and_then(|r| r.slice(&doc.program.instructions))
                    .ok_or(Error::InvalidReference)?;
                turn.budget.charge(code.len())?;
                let mut uses = false;
                let mut independent = true;
                for op in code {
                    match *op {
                        Instruction::Each(..) => return Ok(None),
                        Instruction::Local(i) if i == position => uses = true,
                        Instruction::Apply(..) | Instruction::Host(..) | Instruction::Slot(_) => {
                            independent = false
                        }
                        _ => (),
                    }
                }
                if !uses {
                    continue;
                }
                if !independent || node.kind == 28 || matches!(p.key, 39 | 40 | 276 | 290) {
                    return Ok(None);
                }
                plan.reads.push(Read {
                    instance: index as u32,
                    property: item.properties.start as usize + offset,
                    expression,
                    local,
                });
            }
        }
        Ok(Some(plan))
    }

    pub(super) fn stage(
        turn: &mut Turn<'_, '_>,
        owner: u32,
        value: Value,
    ) -> Result<Option<Update>> {
        if turn
            .state
            .local_plan
            .as_ref()
            .is_none_or(|p| p.owner != owner)
        {
            turn.state.local_plan = Self::build(turn, owner)?;
        }
        let Some(plan) = &turn.state.local_plan else {
            return Ok(None);
        };
        let count = plan.reads.len();
        turn.budget.charge(plan.captures.len())?;
        let mut properties = Vec::with_capacity(count);
        for i in 0..count {
            let read = turn
                .state
                .local_plan
                .as_ref()
                .ok_or(Error::InvalidReference)?
                .reads[i];
            let scope = turn.state.instances[read.instance as usize].locals;
            let old = std::mem::replace(&mut turn.state.locals[read.local], value);
            turn.state.reads.clear();
            let result = turn.eval_scope(read.expression, &[], Some(scope));
            turn.state.locals[read.local] = old;
            let next = result?;
            let prior = turn.state.properties[read.property];
            if !turn.state.reads.is_empty()
                || prior.key == 38
                    && turn.values().truth(prior.value)? != turn.values().truth(next)?
            {
                return Ok(None);
            }
            if prior.value != next {
                properties.push((read.instance, read.property, next));
            }
        }
        Ok(Some(Update { value, properties }))
    }

    pub(super) fn apply(
        &self,
        update: Update,
        locals: &mut [Value],
        properties: &mut [EvaluatedProperty],
        changed: &mut Vec<u32>,
    ) {
        for &at in &self.captures {
            locals[at] = update.value;
        }
        for (instance, at, value) in update.properties {
            properties[at].value = value;
            changed.push(instance);
        }
    }
}
