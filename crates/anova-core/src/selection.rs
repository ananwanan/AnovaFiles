use std::{collections::HashMap, sync::Arc};

use crate::FileEntry;

#[derive(Clone, Default)]
pub struct SelectionState {
    selected: Members,
    pub anchor: Option<Arc<FileEntry>>,
    pub cursor: Option<Arc<FileEntry>>,
}

type Index = HashMap<Arc<FileEntry>, usize>;

// A completed projection already owns the native path -> row lookup. A range
// is just a window into that lookup. Only materialize individual edits.
#[derive(Clone, Default)]
struct Members {
    range: Option<(Arc<Index>, std::ops::Range<usize>)>,
    added: Arc<Index>,
    excluded: Arc<Index>,
}

impl Members {
    fn in_range(&self, item: &Arc<FileEntry>) -> bool {
        self.range
            .as_ref()
            .is_some_and(|(map, span)| map.get(item).is_some_and(|i| span.contains(i)))
    }

    fn entries(&self) -> impl Iterator<Item = &Arc<FileEntry>> {
        self.added
            .keys()
            .chain(self.range.iter().flat_map(move |(map, span)| {
                map.iter().filter_map(move |(entry, i)| {
                    (span.contains(i) && !self.excluded.contains_key(entry)).then_some(entry)
                })
            }))
    }

    fn toggle(&mut self, entry: Arc<FileEntry>, toggle: bool) {
        if self.in_range(&entry) {
            let excluded = Arc::make_mut(&mut self.excluded);
            if excluded.remove(&entry).is_none() && toggle {
                excluded.insert(entry, 0);
            }
        } else {
            let added = Arc::make_mut(&mut self.added);
            if !toggle || added.remove(&entry).is_none() {
                added.insert(entry, 0);
            }
        }
    }
}

impl PartialEq for FileEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for FileEntry {}

impl std::hash::Hash for FileEntry {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl SelectionState {
    pub fn contains(&self, entry: &Arc<FileEntry>) -> bool {
        self.selected.added.contains_key(entry)
            || (self.selected.in_range(entry) && !self.selected.excluded.contains_key(entry))
    }

    pub fn count(&self) -> usize {
        self.selected.added.len()
            + self
                .selected
                .range
                .as_ref()
                .map_or(0, |(_, span)| span.len())
            - self.selected.excluded.len()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn select(&mut self, entry: Arc<FileEntry>, toggle: bool) {
        if !toggle {
            self.selected = Default::default();
        }
        self.selected.toggle(entry.clone(), toggle);
        self.anchor = Some(entry.clone());
        self.cursor = Some(entry);
    }

    pub fn range(&mut self, entries: &[Arc<FileEntry>], end: Arc<FileEntry>, extend: bool) {
        if !extend {
            self.selected = Default::default();
        }
        for entry in entries {
            self.selected.toggle(entry.clone(), false);
        }
        self.anchor.get_or_insert_with(|| end.clone());
        self.cursor = Some(end);
    }

    pub fn select_projection(&mut self, view: &crate::DirectoryView) {
        self.selected = Members {
            range: Some((view.indexes.clone(), 0..view.entries.len())),
            ..Default::default()
        };
        self.anchor = view.entries.first().cloned();
        self.cursor = self.anchor.clone();
    }
    pub fn select_all(&mut self, entries: &[Arc<FileEntry>]) {
        self.selected = Members {
            added: Arc::new(entries.iter().cloned().map(|e| (e, 0)).collect()),
            ..Default::default()
        };
        self.anchor = entries.first().cloned();
        self.cursor = self.anchor.clone();
    }

    pub fn select_range(&mut self, view: &crate::DirectoryView, anchor: usize, end: usize) {
        let (Some(first), Some(last)) = (view.entries.get(anchor), view.entries.get(end)) else {
            return;
        };
        let span = anchor.min(end)..anchor.max(end) + 1;
        if span.len() <= 2048 {
            self.range(&view.entries[span], last.clone(), false);
        } else {
            self.selected = Members {
                range: Some((view.indexes.clone(), span)),
                ..Default::default()
            };
            self.cursor = Some(last.clone());
        }
        self.anchor = Some(first.clone());
    }

    pub fn shares_projection(&self) -> bool {
        self.selected.range.is_some()
    }

    pub fn intersect(&mut self, fresh: Arc<Index>) {
        let get = |e: &Arc<FileEntry>| fresh.get_key_value(e).map(|(key, _)| key.clone());
        if self.count() >= fresh.len() && fresh.keys().all(|e| self.contains(e)) {
            self.cursor = self.cursor.as_ref().and_then(get);
            self.anchor = self.anchor.as_ref().and_then(get);
            self.selected = Members {
                range: Some((fresh.clone(), 0..fresh.len())),
                ..Default::default()
            };
        } else {
            self.retain(get);
        }
    }

    pub fn same_snapshot(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.selected.added, &other.selected.added)
            && Arc::ptr_eq(&self.selected.excluded, &other.selected.excluded)
    }

    pub fn retain(&mut self, mut get: impl FnMut(&Arc<FileEntry>) -> Option<Arc<FileEntry>>) {
        let added = self
            .selected
            .entries()
            .filter_map(&mut get)
            .map(|e| (e, 0))
            .collect::<HashMap<_, _>>()
            .into();
        self.selected = Members {
            added,
            ..Default::default()
        };
        self.anchor = self.anchor.as_ref().and_then(&mut get);
        self.cursor = self.cursor.as_ref().and_then(get);
    }
}

#[derive(Clone)]
pub struct SelectionSnapshot(Members, bool);
impl SelectionState {
    pub fn snapshot(&self) -> SelectionSnapshot {
        SelectionSnapshot(self.selected.clone(), false)
    }
    pub fn single(&self) -> Option<&Arc<FileEntry>> {
        if self.count() == 1 {
            self.selected.entries().next()
        } else {
            None
        }
    }
}
impl SelectionSnapshot {
    pub fn checked(mut self, checked: bool) -> Self {
        self.1 = checked;
        self
    }
    pub fn entries(&self) -> impl Iterator<Item = &Arc<FileEntry>> {
        self.0.entries()
    }
    pub fn requires_validation(&self) -> bool {
        self.1
    }
    pub fn iter_paths(&self) -> impl Iterator<Item = &std::path::Path> {
        self.entries().map(|entry| entry.id.0.as_path())
    }
    pub fn paths(&self) -> std::collections::BTreeSet<std::path::PathBuf> {
        self.entries().map(|e| e.id.0.clone()).collect()
    }
}
