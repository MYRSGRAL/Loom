use super::{ModuleGraph, PRELUDE_BASE};
use crate::{Options, syntax::Location};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceSite {
    pub file: Option<Rc<str>>,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentCall {
    pub name: String,
    pub site: SourceSite,
    pub parent: Option<i32>,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct DebugSymbols {
    pub node_sites: BTreeMap<i32, SourceSite>,
    pub node_calls: BTreeMap<i32, i32>,
    pub calls: Vec<ComponentCall>,
}

pub(super) struct ViewSites {
    pub(super) caller: Option<u64>,
    pub(super) active_call: Option<i32>,
    pub(super) nodes: BTreeMap<i32, u64>,
    pub(super) symbols: DebugSymbols,
    source: Option<Rc<str>>,
    modules: HashMap<i32, Rc<str>>,
    prelude: Vec<Rc<str>>,
}

impl ViewSites {
    pub(super) fn new(options: &Options, modules: Option<&ModuleGraph>) -> Self {
        Self {
            caller: None,
            active_call: None,
            nodes: BTreeMap::new(),
            symbols: DebugSymbols::default(),
            source: options.source_id.map(Rc::from),
            modules: modules
                .into_iter()
                .flat_map(|graph| &graph.sources)
                .map(|(&id, file)| (id, Rc::from(file.as_str())))
                .collect(),
            prelude: options.prelude.into_iter().flat_map(|p| p.section_names()).map(Rc::from).collect(),
        }
    }

    pub(super) fn site(&self, loc: Location, module: i32) -> SourceSite {
        let file = if let Some(file) = self.modules.get(&module).filter(|_| module != 0) {
            Some(file.clone())
        } else if loc.offset >= PRELUDE_BASE {
            let index = ((loc.offset - PRELUDE_BASE) >> 32) as usize;
            Some(self.prelude.get(index).cloned().unwrap_or_else(|| Rc::from("prelude")))
        } else {
            self.source.clone()
        };
        SourceSite { file, line: loc.line, column: loc.column }
    }

    pub(super) fn enter(
        &mut self,
        linked: &str,
        loc: Location,
        module: i32,
        caller: Option<u64>,
    ) -> (Option<u64>, Option<i32>) {
        let outer = (self.caller, self.active_call);
        let shown = linked.strip_prefix('@').and_then(|name| name.split_once('.')).map_or(linked, |(_, name)| name);
        let index = self.symbols.calls.len() as i32;
        self.symbols.calls.push(ComponentCall {
            name: shown.to_owned(),
            site: self.site(loc, module),
            parent: self.active_call,
        });
        self.active_call = Some(index);
        self.caller = caller;
        outer
    }

    pub(super) fn renumber(&mut self, indices: &[i32]) {
        fn move_nodes<T>(values: &mut BTreeMap<i32, T>, indices: &[i32]) {
            for (old, value) in std::mem::take(values) {
                let index = indices[old as usize];
                if index >= 0 {
                    values.insert(index, value);
                }
            }
        }
        move_nodes(&mut self.nodes, indices);
        move_nodes(&mut self.symbols.node_sites, indices);
        move_nodes(&mut self.symbols.node_calls, indices);
    }
}
