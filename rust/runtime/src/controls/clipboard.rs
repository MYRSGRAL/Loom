use super::{
    characters::Characters,
    field::{EditKind, FieldEditor, FieldError, TextEdit},
};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Copy,
    Cut,
    Paste,
}

#[derive(Clone, Copy)]
pub struct Permissions {
    pub editable: bool,
    pub exports: bool,
    pub imports: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ClipboardCall {
    Write { id: u64, text: String },
    Read { id: u64 },
}

#[derive(Debug)]
struct Pending {
    id: u64,
    session: u64,
    revision: u64,
    range: Range<usize>,
    command: Command,
}

#[derive(Default)]
pub struct Clipboard {
    next: u64,
    pending: Option<Pending>,
}

impl Clipboard {
    pub fn request(
        &mut self,
        command: Command,
        rules: &impl Characters,
        field: &mut TextEdit,
        permissions: Permissions,
        session: u64,
        revision: u64,
    ) -> Result<Option<ClipboardCall>, FieldError> {
        let allowed = match command {
            Command::Copy => permissions.exports && !field.selection().is_empty(),
            Command::Cut => {
                permissions.exports && permissions.editable && !field.selection().is_empty()
            }
            Command::Paste => permissions.imports && permissions.editable,
        };
        if !allowed {
            return Ok(None);
        }
        let Some(id) = self.next.checked_add(1) else {
            return Ok(None);
        };
        if command == Command::Paste {
            field.unmark(rules)?;
        }
        self.begin(id, session, revision, field.selection(), command);
        Ok(Some(if command == Command::Paste {
            ClipboardCall::Read { id }
        } else {
            ClipboardCall::Write {
                id,
                text: field.selected().to_owned(),
            }
        }))
    }

    fn begin(
        &mut self,
        id: u64,
        session: u64,
        revision: u64,
        range: Range<usize>,
        command: Command,
    ) {
        self.next = id;
        self.pending = Some(Pending {
            id,
            session,
            revision,
            range,
            command,
        });
    }

    pub fn copy_from_menu(
        &mut self,
        field: &mut FieldEditor,
        permissions: Permissions,
        revision: u64,
    ) -> Option<ClipboardCall> {
        let id = self.next.checked_add(1)?;
        let text = field.copy_from_menu(permissions.exports)?;
        self.begin(
            id,
            field.session,
            revision,
            field.edit.selection(),
            Command::Copy,
        );
        Some(ClipboardCall::Write { id, text })
    }

    pub fn complete(
        &mut self,
        id: u64,
        session: u64,
        revision: u64,
        field: &mut TextEdit,
        rules: &impl Characters,
        permissions: Permissions,
        success: bool,
        text: Option<&str>,
    ) -> Result<bool, FieldError> {
        let Some(pending) = &self.pending else {
            return Ok(false);
        };
        if pending.id != id {
            return Ok(false);
        }
        if pending.session != session
            || pending.revision != revision
            || pending.range != field.selection()
            || !success
        {
            self.pending = None;
            return Ok(false);
        }
        let changed = match pending.command {
            Command::Copy => true,
            Command::Cut if permissions.editable && permissions.exports => {
                field.replace(rules, "", EditKind::Other)?
            }
            Command::Paste if permissions.editable && permissions.imports => {
                if let Some(text) = text {
                    let paste = field.paste_text(rules, text)?;
                    field.replace(rules, &paste, EditKind::Other)?
                } else {
                    false
                }
            }
            _ => false,
        };
        self.pending = None;
        Ok(changed)
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }
}
