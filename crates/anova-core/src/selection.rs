use std::{collections::HashMap, sync::Arc};

use crate::FileEntry;

#[derive(Default)]
pub struct SelectionState {
    selected: Arc<HashMap<Arc<FileEntry>, usize>>,
    pub anchor: Option<Arc<FileEntry>>,
    pub cursor: Option<Arc<FileEntry>>,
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
        self.selected.contains_key(entry)
    }

    pub fn count(&self) -> usize {
        self.selected.len()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn select(&mut self, entry: Arc<FileEntry>, toggle: bool) {
        if !toggle {
            self.selected = Default::default();
        }
        if !toggle || Arc::make_mut(&mut self.selected).remove(&entry).is_none() {
            Arc::make_mut(&mut self.selected).insert(entry.clone(), 0);
        }
        self.anchor = Some(entry.clone());
        self.cursor = Some(entry);
    }

    pub fn range(&mut self, entries: &[Arc<FileEntry>], end: Arc<FileEntry>, extend: bool) {
        if !extend {
            self.selected = Default::default();
        }
        Arc::make_mut(&mut self.selected).extend(entries.iter().cloned().map(|e| (e, 0)));
        self.anchor.get_or_insert_with(|| end.clone());
        self.cursor = Some(end);
    }

    pub fn select_projection(&mut self, view: &crate::DirectoryView) {
        self.selected = view.indexes.clone();
        self.anchor = view.entries.first().cloned();
        self.cursor = self.anchor.clone();
    }
    pub fn select_all(&mut self, entries: &[Arc<FileEntry>]) {
        self.selected = Arc::new(entries.iter().cloned().map(|e| (e, 0)).collect());
        self.anchor = entries.first().cloned();
        self.cursor = self.anchor.clone();
    }

    pub fn retain(&mut self, mut get: impl FnMut(&Arc<FileEntry>) -> Option<Arc<FileEntry>>) {
        self.selected = self
            .selected
            .keys()
            .filter_map(&mut get)
            .map(|e| (e, 0))
            .collect::<HashMap<_, _>>()
            .into();
        self.anchor = self.anchor.as_ref().and_then(&mut get);
        self.cursor = self.cursor.as_ref().and_then(get);
    }
}

#[derive(Clone)]
pub struct SelectionSnapshot(Arc<HashMap<Arc<FileEntry>, usize>>, bool);
impl SelectionState {
    pub fn snapshot(&self) -> SelectionSnapshot {
        SelectionSnapshot(self.selected.clone(), false)
    }
    pub fn single(&self) -> Option<&Arc<FileEntry>> {
        if self.count() == 1 {
            self.selected.keys().next()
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
        self.0.keys()
    }
    pub fn requires_validation(&self) -> bool {
        self.1
    }
    pub fn iter_paths(&self) -> impl Iterator<Item = &std::path::Path> {
        self.0.keys().map(|entry| entry.id.0.as_path())
    }
    pub fn paths(&self) -> std::collections::BTreeSet<std::path::PathBuf> {
        self.0.keys().map(|e| e.id.0.clone()).collect()
    }
}
