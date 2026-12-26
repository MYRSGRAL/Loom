use crate::{check::Environment, files, json, protocol::Fields};
use loom_compiler::{Prelude, libraries::Library};
use std::{collections::BTreeMap, fs, path::Path};

pub struct Profile {
    pub name: String,
    pub prelude: Option<String>,
    pub prelude_path: Option<std::path::PathBuf>,
    pub prelude_docs: Option<String>,
    pub docs: BTreeMap<String, String>,
    pub modules: BTreeMap<String, String>,
    pub icons: Option<loom_vectors::table::Table>,
    pub contracts: crate::catalog::Catalog,
    pub libraries: Vec<Library>,
}

impl Profile {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let body = files::bytes(&dir.join("profile.json"), 2 << 20, false)?;
        let value = json::read(&body, 65_536, 24, true).ok_or("Invalid JSON")?;
        let name = value
            .string("name")
            .ok_or("profile name must be text")?
            .into();
        let read =
            |p: &str| fs::read_to_string(files::profile_path(dir, p)?).map_err(|e| e.to_string());
        let prelude = value.string("prelude").map(read).transpose()?;
        let prelude_path = value
            .string("prelude")
            .map(|p| files::profile_path(dir, p))
            .transpose()?;
        let prelude_docs = value.string("preludeDocs").map(read).transpose()?;
        let mut docs = BTreeMap::new();
        if let Some(entries) = value.field("docs").as_record() {
            for (name, path) in entries.iter() {
                if !name.is_empty()
                    && name.len() <= 64
                    && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                {
                    docs.insert(
                        name.to_string(),
                        read(path.as_str().ok_or("doc path must be text")?)?,
                    );
                }
            }
        }
        let mut libraries = Vec::new();
        for lib in value
            .field("libraries")
            .as_list()
            .ok_or("profile libraries must be a list")?
        {
            let path = files::profile_path(dir, lib.as_str().ok_or("library path must be text")?)?;
            libraries.push(library(&path)?);
        }
        let icons = value
            .string("icons")
            .map(|raw| icon_table(&files::profile_path(dir, raw)?))
            .transpose()?;
        let mut modules = BTreeMap::new();
        if let Some(paths) = value.field("modules").as_record() {
            for (name, path) in paths.iter() {
                if !name.split_once(':').is_some_and(|(prefix, key)| {
                    !prefix.is_empty()
                        && !key.is_empty()
                        && prefix != "loom"
                        && !name.contains(['/', '\\'])
                }) {
                    return Err(format!("Invalid host module {name}"));
                }
                let path =
                    files::profile_path(dir, path.as_str().ok_or("module path must be text")?)?;
                let text = String::from_utf8(files::bytes(&path, 1 << 20, true)?)
                    .map_err(|_| "module must be UTF-8 and at most 1 MiB")?;
                modules.insert(name.to_string(), text.replace("\r\n", "\n"));
            }
        }
        let contracts = value
            .string("contracts")
            .map(|raw| crate::catalog::load(&files::profile_path(dir, raw)?))
            .transpose()?
            .unwrap_or_default();
        if let Some(path) = value.string("referencePrelude") {
            read(path)?;
        }
        Ok(Self {
            name,
            prelude,
            prelude_docs,
            prelude_path,
            docs,
            libraries,
            contracts,
            icons,
            modules,
        })
    }

    pub fn configure(self, env: &mut Environment) -> Result<(), String> {
        if let Some(source) = self.prelude {
            env.prelude = Some(Prelude::parse(&source).map_err(|e| e.to_string())?)
        }
        env.modules = self.modules;
        for lib in self.libraries {
            env.libraries.declare(lib)
        }
        Ok(())
    }
}

pub fn library(path: &Path) -> Result<Library, String> {
    let data = files::bytes(path, 2 << 20, false)?;
    let source = std::str::from_utf8(&data).map_err(|_| "Invalid JSON")?;
    json::read(&data, 65_536, 24, true).ok_or("Invalid JSON")?;
    Library::from_json(source)
}

pub fn icon_table(path: &Path) -> Result<loom_vectors::table::Table, String> {
    use loom_vectors::{
        table::{MAX_ICON_SET_BYTES, MAX_ICON_SET_ENTRIES, Table},
        vector::Limits,
    };
    if path
        .metadata()
        .is_ok_and(|m| m.len() > MAX_ICON_SET_BYTES as u64)
    {
        return Err("Icon table too large".into());
    }
    let bytes = files::bytes(path, MAX_ICON_SET_BYTES, true)?;
    let table = Table::open(bytes, Limits::SKIN_ICON)?;
    if table.len() > MAX_ICON_SET_ENTRIES {
        return Err("Too many icons".into());
    }
    Ok(table)
}
