//! The explorer API can be used to gain insight into either the construction
//! or matching processes of the regex-filtered graph.
//!
//! It should not be used in production, as it's a lot more expensive and
//! much easier to misuse than the normal API.
use crate::{Builder, mapper};
use aho_corasick::AhoCorasick;
use std::collections::BTreeSet;
use std::fmt::Formatter;

/// A variant form of [`crate::Regexes`] which exposes insight into the
/// automaton's processing and internals.
///
/// *Significantly* more expensive than [`crate::Regexes`].
pub struct Explorer {
    /// Extracts atom indexes from an input
    aho: AhoCorasick,
    /// The mapper provides a DAG from atom indexes to regex indexes.
    mapper: mapper::Mapper,
    /// mapping of regex index to its entry
    regex_to_entry: Vec<usize>,
    /// mapping of atom (index) to every regex (index) it can affect
    atom_to_regexes: Vec<BTreeSet<usize>>,
    /// Alongside [`regex_to_entry`], provides a DAG from regex index
    /// to atom index.
    children: Vec<Vec<usize>>,
    /// Maps entries back to atom indexes, and from there atoms.
    /// `usize::MAX` is used for non-atom entries.
    entry_to_atom: Vec<usize>,
    /// Sequence of actual atoms, as the aho graph does not support
    /// extracting its inputs.
    atoms: Vec<String>,
    // /// Sequence of input regexes, probably not the most useful but
    // /// to get the original patterns.
    // regexes: Vec<regex::Regex>,
}

/// Builds an index from each atom index to every regex it *could* activate.
fn build_regex_index(atoms: &[String], m: &mapper::Mapper) -> Vec<BTreeSet<usize>> {
    let mut index = vec![BTreeSet::new(); atoms.len()];
    let mut visited = BTreeSet::new();
    let mut todo = Vec::new();
    for (atom_index, _) in atoms.iter().enumerate() {
        visited.clear();
        let regexes = &mut index[atom_index];
        todo.push(m.atom_to_entry[atom_index]);
        while let Some(entry) = todo.pop()
            && visited.insert(entry)
        {
            let entry = &&m.entries[entry];
            todo.extend(&entry.parents);
            regexes.extend(&entry.regexps);
        }
    }
    index
}

impl TryFrom<Builder> for Explorer {
    type Error = super::BuildError;

    fn try_from(
        Builder {
            regexes,
            mapper_builder,
        }: Builder,
    ) -> Result<Self, Self::Error> {
        let (mapper, atoms) = mapper_builder.build();
        let prefilter = AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .prefilter(true)
            .build(&atoms)?;

        let mut entry_to_atom = vec![usize::MAX; mapper.entries.len()];
        for (atom, entry) in mapper.atom_to_entry.iter().enumerate() {
            entry_to_atom[*entry] = atom;
        }
        let mut children = vec![Vec::new(); mapper.entries.len()];
        let mut regex_to_entry = vec![usize::MAX; regexes.len()];
        for (idx, entry) in mapper.entries.iter().enumerate() {
            for p in &entry.parents {
                children[*p].push(idx);
            }
            for r in &entry.regexps {
                regex_to_entry[*r] = idx;
            }
        }

        let atom_to_regexes = build_regex_index(&atoms, &mapper);

        Ok(Explorer {
            atoms,
            mapper,
            aho: prefilter,
            entry_to_atom,
            regex_to_entry,
            children,
            atom_to_regexes,
        })
    }
}

impl Explorer {
    /// List of generated atoms.
    pub fn atoms(&self) -> &[String] {
        &self.atoms
    }

    /// Returns all the atoms matched in the input.
    ///
    /// During the normal matching process, this is then fed to the prefilter.
    pub fn matching_atoms(&self, s: &str) -> impl Iterator<Item = usize> {
        self.aho
            .find_overlapping_iter(s)
            .map(|m| m.pattern().as_usize())
    }

    /// Performs regex prefiltering: returns only regexes which *could* match
    /// an input based on the provided atoms. This includes the regexes which
    /// can not be prefiltered.
    ///
    /// During the normal matching process, the output is looked up in the
    /// regexes array and checked against the input using
    /// [`regex::Regex::is_match`].
    ///
    /// This corresponds to [RE2::FilteredRE2::AllMatches](https://github.com/google/re2/blob/f8d59480c652c6ced3de7de5a54f43769c6feb1a/re2/filtered_re2.h#L81-L87).
    pub fn prefilter(&self, sc: &mut crate::Scratchpad, atoms: impl Iterator<Item = usize>) {
        self.mapper.prefilter(sc, atoms)
    }

    /// Performs regex selection: returns every regex which can be affected by
    /// an input atom.
    pub fn atom_to_all(&self, atoms: impl Iterator<Item = usize>) -> impl Iterator<Item = usize> {
        atoms.flat_map(|atom| &self.atom_to_regexes[atom]).copied()
    }
}

/// atoms -> regexes
impl Explorer {
    /// Returns all the regexes which can trigger based on this atom, they
    /// may or may not *require* this atom.
    pub fn regexes_for_atom(&self, atom: &str) -> Option<impl Iterator<Item = usize>> {
        let atom_idx = self.atoms.iter().position(|a| a == atom)?;
        let mut regexes = BTreeSet::new();
        let mut stack = vec![self.mapper.atom_to_entry[atom_idx]];
        while let Some(entry_idx) = stack.pop() {
            let entry = &self.mapper.entries[entry_idx];
            regexes.extend(&entry.regexps);
            stack.extend(&entry.parents);
        }
        Some(regexes.into_iter())
    }
    /// Returns all the regexes which require the specified atom
    pub fn regexes_needing_atom(&self, atom: &str) -> Option<impl Iterator<Item = usize>> {
        let atom_idx = self.atoms.iter().position(|a| a == atom)?;
        let mut regexes = BTreeSet::new();
        let mut stack = vec![self.mapper.atom_to_entry[atom_idx]];
        while let Some(entry_idx) = stack.pop() {
            let entry = &self.mapper.entries[entry_idx];
            if entry.propagate_up_at_count == self.children[entry_idx].len() {
                regexes.extend(&entry.regexps);
                stack.extend(&entry.parents);
            }
        }
        Some(regexes.into_iter())
    }
}

/// regex -> atoms
impl Explorer {
    /// Returns the [`Formula`] (atoms and their combination) for this regex.
    ///
    /// Returns an outer `None` if the index is out of range, returns an inner
    /// `None` if the regex has no formula: if no interesting atoms can be found
    /// for the regex, it's always returned from the prefilter.
    pub fn regex_formula(
        &self,
        index: usize,
        sc: &crate::Scratchpad,
    ) -> Option<Option<Formula<'_>>> {
        if self.mapper.unfiltered.contains(&index) {
            return Some(None);
        }
        let &root_idx = self.regex_to_entry.get(index)?;
        Some(Some(self.formulify(root_idx, sc)))
    }
    fn formulify(&self, n: usize, sc: &crate::Scratchpad) -> Formula<'_> {
        let entry = &self.mapper.entries[n];
        let activated = sc.counts.get(n) >= Some(&entry.propagate_up_at_count);
        let atom = self.entry_to_atom[n];
        if atom != usize::MAX {
            return Formula::Atom(activated, self.atoms[atom].as_str());
        }
        let children = &self.children[n];
        match (entry.propagate_up_at_count, children.len()) {
            (1, 1) => self.formulify(children[0], sc),
            (1, _) => Formula::Or(
                activated,
                children.iter().map(|&i| self.formulify(i, sc)).collect(),
            ),
            (a, b) if a == b => Formula::And(
                activated,
                children.iter().map(|&i| self.formulify(i, sc)).collect(),
            ),
            (a, b) => panic!(
                "inconsistent entry: propagate_up={a} should be either 1 or the \
                number of children {b}"
            ),
        }
    }
}

/// Formula node
pub enum Formula<'e> {
    /// A single atom from the graph
    Atom(bool, &'e str),
    /// Activated if every child is activated
    And(bool, Vec<Formula<'e>>),
    /// Activated if any child is activated
    Or(bool, Vec<Formula<'e>>),
}
impl std::fmt::Debug for Formula<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Formula::Atom(true, s) => write!(f, "[{s}]"),
            Formula::Atom(false, s) => write!(f, "{s:?}"),
            Formula::And(act, ss) => {
                f.write_str(if *act { "AND[" } else { "AND(" })?;
                let mut it = ss.iter();
                if let Some(s) = it.next() {
                    write!(f, "{s:?}")?;
                    for s in it {
                        write!(f, " {s:?}")?;
                    }
                }
                f.write_str(if *act { "]" } else { ")" })
            }
            Formula::Or(act, ss) => {
                f.write_str(if *act { "OR[" } else { "OR(" })?;
                let mut it = ss.iter();
                if let Some(s) = it.next() {
                    write!(f, "{s:?}")?;
                    for s in it {
                        write!(f, " {s:?}")?;
                    }
                }
                f.write_str(if *act { "]" } else { ")" })
            }
        }
    }
}
