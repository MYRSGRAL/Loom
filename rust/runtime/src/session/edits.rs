use super::*;
use crate::document::Instruction;
use crate::values::COLLECTION_LIMIT;

impl Turn<'_, '_> {
    fn write_record(&mut self, id: u32, key: StringId, value: Value) -> Result<Value> {
        let v = self.values();
        let (keys, items) = v.record(id)?;
        let at = v.field_position(keys, v.string(key)?)?;
        let mut keys = keys.to_vec();
        let mut items = items.to_vec();
        if let Some(pos) = at {
            items[pos] = value;
        } else {
            if keys.len() == COLLECTION_LIMIT {
                return Ok(Value::Record(id));
            }
            keys.push(key);
            items.push(value);
        }
        self.budget.charge(items.len())?;
        self.state.arena.record(&self.doc.constants, &keys, &items)
    }

    pub(super) fn edit_member(
        &mut self,
        slot: SlotId,
        index: ExprId,
        field: Option<StringId>,
        expr: ExprId,
        locals: &[Value],
    ) -> Result<()> {
        let value = self.eval(expr, locals)?;
        let at = self.eval(index, locals)?;
        let current = self.state.slots[slot.0 as usize];
        let updated = match current {
            Value::List(range) => {
                let Some(i) = self
                    .values()
                    .integer(at)
                    .and_then(|i| usize::try_from(i).ok())
                    .filter(|&i| i < range.count as usize)
                else {
                    return Ok(());
                };
                let mut items = self.values().list(range)?.to_vec();
                self.budget.charge(items.len())?;
                items[i] = if let Some(key) = field {
                    let Value::Record(id) = items[i] else {
                        return Ok(());
                    };
                    self.write_record(id, key, value)?
                } else {
                    value
                };
                self.state.arena.list(&items)?
            }
            Value::Record(id) => {
                let program = &self.doc.program;
                let code = program.expressions[index.0 as usize]
                    .slice(&program.instructions)
                    .ok_or(Error::InvalidReference)?;
                if let Some(key) = field
                    && matches!(code, [Instruction::Push(Value::Null)])
                {
                    self.write_record(id, key, value)?
                } else {
                    let text = self.values().text(at)?;
                    let new = if let Some(key) = field {
                        let Value::Record(child) = self.values().lookup(current, &text)? else {
                            return Ok(());
                        };
                        self.write_record(child, key, value)?
                    } else {
                        value
                    };
                    let Value::String(key) = self.state.arena.string(text)? else {
                        return Ok(());
                    };
                    self.write_record(id, key, new)?
                }
            }
            _ => return Ok(()),
        };
        self.assign(slot, updated)
    }

    pub(super) fn edit_list(
        &mut self,
        slot: SlotId,
        expr: ExprId,
        append: bool,
        locals: &[Value],
    ) -> Result<()> {
        let mut list = match self.state.slots[slot.0 as usize] {
            Value::List(range) => {
                if append && range.count as usize >= COLLECTION_LIMIT {
                    return Ok(());
                }
                self.budget.charge(range.count as usize)?;
                self.values().list(range)?.to_vec()
            }
            _ => Vec::new(),
        };
        let operand = self.eval(expr, locals)?;
        if append {
            list.push(operand);
        } else {
            let Some(index) = self
                .values()
                .integer(operand)
                .and_then(|i| usize::try_from(i).ok())
                .filter(|&i| i < list.len())
            else {
                return Ok(());
            };
            list.remove(index);
        }
        let value = self.state.arena.list(&list)?;
        self.assign(slot, value)
    }

    pub(super) fn assign(&mut self, slot: SlotId, value: Value) -> Result<()> {
        let old = *self
            .state
            .slots
            .get(slot.0 as usize)
            .ok_or(Error::InvalidReference)?;
        if std::mem::discriminant(&old) == std::mem::discriminant(&value)
            && self.values().equal(old, value)?
        {
            return Ok(());
        }
        if self.trust != Trust::App {
            let values = Values {
                constants: &self.doc.constants,
                arena: &self.state.arena,
            };
            self.state.usage.replace(values, slot, value)?;
        }
        self.state.written.push(slot);
        self.state.slots[slot.0 as usize] = value;
        self.state.animation_ms = self.state.animation_ms.max(self.animation_ms);
        Ok(())
    }
}
