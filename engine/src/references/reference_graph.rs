//! R209: exact value and metadata indexes beside structural/edit filing.
//! They are present only in documents with reference-returning calculations.
use crate::address::Address;
use crate::document::Document;
use crate::graph::{Dependent, Filing, Graph, Id, Source};
use crate::read::Context;

impl Document {
    /// A Name's current spelling appears in formulas that mention its id.
    /// Their metadata readers can change even when their values do not.
    pub(crate) fn name_spelling_changed(&mut self, name: crate::names::NameId) {
        if !self.calc.built {
            return;
        }
        if self
            .calc
            .metadata_graph
            .as_ref()
            .is_none_or(|graph| graph.capacity() == 0)
        {
            self.touch_volatile();
            return;
        }
        let mut sources = Vec::new();
        self.calc.graph.dependents(&Address::name(name), &mut sources);
        let mut readers = Vec::new();
        for source in sources {
            let Some(Dependent::Formula(at)) = self.calc.graph.who(source) else {
                continue;
            };
            if self.formula_at(at).is_some_and(|formula| {
                formula
                    .tree()
                    .references()
                    .iter()
                    .any(|reference| reference.target == crate::formula::Target::Name(name))
            }) {
                self.metadata_readers(at, &mut readers);
            }
        }
        readers.sort_unstable();
        readers.dedup();
        self.mark_ids(&readers);
        self.touch_volatile();
    }

    fn value_filings(&self, who: &Dependent) -> Vec<Filing> {
        match who {
            Dependent::Formula(at) if self.calc.dynamic.contains(at) => {
                self.calc.dynamic_reads.get(at).cloned().unwrap_or_default()
            }
            Dependent::Formula(at) => self
                .formula_at(at)
                .map(|f| self.filed(f.tree(), Context::of(at), false))
                .unwrap_or_default(),
            Dependent::Check(_) => self
                .calc
                .graph
                .id(who)
                .map(|id| self.filings_of(id))
                .unwrap_or_default(),
        }
    }

    fn metadata_filings(&self, who: &Dependent) -> Vec<Filing> {
        let Dependent::Formula(at) = who else { return vec![] };
        if self.calc.dynamic.contains(at) {
            return self.calc.dynamic_metadata.get(at).cloned().unwrap_or_default();
        }
        let Some(formula) = self.formula_at(at) else {
            return vec![];
        };
        let values = self.filed(formula.tree(), Context::of(at), false);
        self.filings(formula.tree(), Context::of(at))
            .into_iter()
            .filter(|f| !values.contains(f))
            .collect()
    }

    pub(crate) fn rebuild_value_graph(&mut self) {
        if self.calc.dynamic.is_empty() {
            self.calc.value_graph = None;
            self.calc.metadata_graph = None;
            return;
        }
        let mut readers = Vec::new();
        let mut inspectors = Vec::new();
        for id in 0..self.calc.graph.capacity() as Id {
            let Some(who) = self.calc.graph.who(id).cloned() else {
                continue;
            };
            let filings = self.value_filings(&who);
            let metadata = self.metadata_filings(&who);
            if !metadata.is_empty() {
                inspectors.push((who.clone(), Source::Check(metadata.clone()), metadata));
            }
            let source = match &who {
                Dependent::Formula(at) if !self.calc.dynamic.contains(at) => self
                    .calc
                    .graph
                    .source(id)
                    .cloned()
                    .unwrap_or_else(|| Source::Check(filings.clone())),
                _ => Source::Check(filings.clone()),
            };
            readers.push((who, source, filings));
        }
        let mut graph = Graph::default();
        graph.build(readers);
        self.calc.value_graph = Some(graph);
        let mut graph = Graph::default();
        graph.build(inspectors);
        self.calc.metadata_graph = Some(graph);
    }

    pub(crate) fn unfile_value_reader(&mut self, who: &Dependent) {
        if let Some(graph) = &self.calc.value_graph
            && let Some(id) = graph.id(who)
        {
            let filings = if graph.grouped(id) {
                vec![]
            } else {
                match graph.source(id) {
                    Some(Source::Check(f)) => f.clone(),
                    Some(Source::Formula(f)) => {
                        self.filed(self.current(who.address(), f).tree(), Context::of(who.address()), false)
                    }
                    None => vec![],
                }
            };
            if let Some(graph) = &mut self.calc.value_graph {
                graph.unfile(id, &filings);
            }
        }
        if let Some(graph) = &mut self.calc.metadata_graph
            && let Some(id) = graph.id(who)
        {
            let filings = match graph.source(id) {
                Some(Source::Check(f)) => f.clone(),
                _ => vec![],
            };
            graph.unfile(id, &filings);
        }
    }

    pub(crate) fn refile_value_reader(&mut self, who: Dependent) {
        if self.calc.value_graph.is_none() {
            if !self.calc.dynamic.is_empty() {
                self.rebuild_value_graph();
            }
            return;
        }
        self.unfile_value_reader(&who);
        let filings = self.value_filings(&who);
        let metadata = self.metadata_filings(&who);
        let source = Source::Check(filings.clone());
        if let Some(graph) = &mut self.calc.value_graph {
            graph.file(who.clone(), source, filings, [None, None, None, None]);
        }
        if !metadata.is_empty()
            && let Some(graph) = &mut self.calc.metadata_graph
        {
            graph.file(who, Source::Check(metadata.clone()), metadata, [None, None, None, None]);
        }
    }

    fn mapped_ids(&self, graph: &Graph, ids: &mut Vec<Id>) {
        ids.retain_mut(|id| {
            if let Some(mapped) = graph.who(*id).and_then(|who| self.calc.graph.id(who)) {
                *id = mapped;
                true
            } else {
                false
            }
        });
    }

    pub(crate) fn value_ids(&self, ids: &mut Vec<Id>) {
        if let Some(graph) = &self.calc.value_graph {
            self.mapped_ids(graph, ids);
        }
    }

    pub(crate) fn metadata_readers(&self, at: &Address, out: &mut Vec<Id>) {
        if let Some(graph) = &self.calc.metadata_graph {
            let mut found = Vec::new();
            graph.dependents(at, &mut found);
            self.mapped_ids(graph, &mut found);
            out.extend(found);
        }
    }
}
