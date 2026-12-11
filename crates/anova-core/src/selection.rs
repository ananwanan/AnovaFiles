use std::{collections::HashSet, sync::Arc};

use crate::FileEntry;

#[derive(Default)]
pub struct SelectionState {
    selected: HashSet<Arc<FileEntry>>,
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
        self.selected.contains(entry)
    }

    pub fn count(&self) -> usize {
        self.selected.len()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn select(&mut self, entry: Arc<FileEntry>, toggle: bool) {
        if !toggle {
            self.selected.clear();
        }
        if !toggle || !self.selected.remove(&entry) {
            self.selected.insert(entry.clone());
        }
        self.anchor = Some(entry.clone());
        self.cursor = Some(entry);
    }

    pub fn range(&mut self, entries: &[Arc<FileEntry>], end: Arc<FileEntry>, extend: bool) {
        if !extend {
            self.selected.clear();
        }
        self.selected.extend(entries.iter().cloned());
        self.anchor.get_or_insert_with(|| end.clone());
        self.cursor = Some(end);
    }

    pub fn select_all(&mut self, entries: &[Arc<FileEntry>]) {
        self.selected = entries.iter().cloned().collect();
        self.anchor = entries.first().cloned();
        self.cursor = self.anchor.clone();
    }

    pub fn retain(&mut self, mut get: impl FnMut(&Arc<FileEntry>) -> Option<Arc<FileEntry>>) {
        self.selected = self
            .selected
            .drain()
            .filter_map(|entry| get(&entry))
            .collect();
        self.anchor = self.anchor.as_ref().and_then(&mut get);
        self.cursor = self.cursor.as_ref().and_then(get);
    }
}
