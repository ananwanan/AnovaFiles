use std::{collections::HashMap, sync::Arc};

use crate::FileEntry;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SortColumn {
    #[default]
    Name,
    Modified,
    Kind,
    Size,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SortState {
    pub column: SortColumn,
    pub descending: bool,
}

impl SortState {
    pub fn toggle(&mut self, column: SortColumn) {
        self.descending = self.column == column && !self.descending;
        self.column = column;
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ViewOptions {
    pub sort: SortState,
    pub query: String,
    pub show_hidden: bool,
    pub grid: bool,
}

#[derive(Default)]
pub struct DirectoryView {
    pub entries: Vec<Arc<FileEntry>>,
    pub bytes: u64,
    pub sized_files: usize,
    pub files: usize,
    pub total: usize,
    pub indexes: Arc<HashMap<Arc<FileEntry>, usize>>,
}

impl DirectoryView {
    pub fn index(&self, entry: &Arc<FileEntry>) -> Option<usize> {
        self.indexes.get(entry).copied()
    }
}

impl ViewOptions {
    pub fn includes(&self, entry: &FileEntry) -> bool {
        (self.show_hidden || !entry.hidden)
            && (self.query.is_empty()
                || entry
                    .name
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&self.query))
    }

    pub fn project(
        &self,
        entries: &[Arc<FileEntry>],
        cancelled: impl Fn() -> bool,
    ) -> Option<DirectoryView> {
        let mut view = DirectoryView {
            total: entries.len(),
            ..Default::default()
        };
        let mut candidates = Vec::with_capacity(if self.query.is_empty() {
            entries.len()
        } else {
            0
        });
        for entry in entries {
            if cancelled() {
                return None;
            }
            if self.show_hidden || !entry.hidden {
                let name = entry.name.to_string_lossy().to_lowercase();
                if self.query.is_empty() || name.contains(&self.query) {
                    candidates.push((name, entry));
                }
            }
        }
        candidates.sort_unstable_by(|(a_name, a), (b_name, b)| {
            let ordering = match self.sort.column {
                SortColumn::Name => a_name.cmp(b_name),
                SortColumn::Modified => a.modified.cmp(&b.modified),
                SortColumn::Kind => a.kind.cmp(&b.kind),
                SortColumn::Size => a.size.cmp(&b.size),
            };
            b.kind
                .is_directory()
                .cmp(&a.kind.is_directory())
                .then(if self.sort.descending {
                    ordering.reverse()
                } else {
                    ordering
                })
                .then_with(|| a_name.cmp(b_name))
                .then_with(|| a.id.cmp(&b.id))
        });
        view.entries.reserve(candidates.len());
        Arc::make_mut(&mut view.indexes).reserve(candidates.len());
        for (_, entry) in candidates {
            if cancelled() {
                return None;
            }
            view.push(entry.clone());
        }
        Some(view)
    }
}

impl DirectoryView {
    pub fn push(&mut self, entry: Arc<FileEntry>) {
        self.files += usize::from(!entry.kind.is_directory());
        if let Some(bytes) = entry.size {
            self.bytes = self.bytes.saturating_add(bytes);
            self.sized_files += 1;
        }
        Arc::make_mut(&mut self.indexes).insert(entry.clone(), self.entries.len());
        self.entries.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EntryId, EntryKind};
    use std::{cell::Cell, time::Instant};

    fn fixture(index: usize) -> Arc<FileEntry> {
        let name = format!("Demo {index:07} 日本語 🐈.txt");
        Arc::new(FileEntry {
            identity: None,
            id: EntryId(std::path::Path::new("Pictures").join(&name)),
            name: name.into(),
            kind: EntryKind::File,
            size: Some(index as u64),
            modified: None,
            hidden: false,
        })
    }

    #[test]
    fn snapshot_excludes_later_arrivals() {
        let mut view = DirectoryView::default();
        view.push(fixture(1));
        let mut selection = crate::SelectionState::default();
        selection.select_projection(&view);
        let snapshot = selection.snapshot();
        view.push(fixture(2));
        assert!(!selection.contains(&fixture(2)));
        selection.select(fixture(3), true);
        assert_eq!(snapshot.paths(), [fixture(1).id.0.clone()].into());
    }
    #[test]
    fn reversed_range_toggles_preserve_snapshots_and_reconcile_live_entries() {
        let entries: Vec<_> = (0..5000).map(fixture).collect();
        let view = ViewOptions::default().project(&entries, || false).unwrap();
        let mut pick = crate::SelectionState::default();
        pick.select_range(&view, 4096, 2);
        let old = pick.clone();
        assert_eq!(old.count(), 4095);
        let snap = old.snapshot();
        pick.select(fixture(2), true);
        pick.select(fixture(1), true);
        assert!(!pick.same_snapshot(&old));
        assert_eq!(pick.count(), 4095);
        assert!(!pick.contains(&fixture(2)));
        assert!(pick.contains(&fixture(1)));
        assert_eq!(snap.entries().count(), 4095);
        assert!(snap.entries().any(|entry| entry.id == fixture(2).id));
        let next = ViewOptions::default()
            .project(&[fixture(1), fixture(2), fixture(3), fixture(4999)], || {
                false
            })
            .unwrap();
        pick.intersect(next.indexes.clone());
        assert_eq!(pick.count(), 2);
        assert!(
            pick.snapshot()
                .entries()
                .all(|e| Arc::ptr_eq(e, &next.entries[next.index(e).unwrap()]))
        );
        assert!(!pick.contains(&fixture(4999)));
    }
    #[test]
    fn cancelled_projection_does_not_publish() {
        let entries: Vec<_> = (0..512).map(fixture).collect();
        let seen = Cell::new(0);
        let result = ViewOptions::default().project(&entries, || {
            seen.set(seen.get() + 1);
            seen.get() > 100
        });
        assert!(result.is_none());
    }

    #[test]
    #[ignore = "synthetic stress test covering up to one million entries"]
    fn synthetic_projection_stress() {
        let count = std::env::var("ANOVA_STRESS_ENTRIES")
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(1_000);
        let entries: Vec<_> = (0..count).rev().map(fixture).collect();
        let start = Instant::now();
        let view = ViewOptions::default().project(&entries, || false).unwrap();
        let elapsed = start.elapsed();
        assert_eq!(view.entries.len(), count);
        assert_eq!(view.entries[0].size, Some(0));
        assert_eq!(view.entries[count - 1].size, Some(count as u64 - 1));
        eprintln!("Synthetic {count}: sorted projection in {elapsed:.2?}");
    }
}
