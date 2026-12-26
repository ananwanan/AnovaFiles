#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabId(pub u64);

pub struct Tab<P> {
    pub id: TabId,
    pub panes: Vec<P>,
    pub side: usize,
    pub ratio: f32,
}
pub struct Workspace<P> {
    pub tabs: Vec<Tab<P>>,
    pub active: usize,
    next: u64,
}
impl<P> Workspace<P> {
    pub fn new(first: P) -> Self {
        Self {
            tabs: vec![Tab {
                id: TabId(1),
                panes: vec![first],
                side: 0,
                ratio: 0.5,
            }],
            active: 0,
            next: 2,
        }
    }
    pub fn allocate(&mut self) -> u64 {
        let n = self.next;
        self.next += 1;
        n
    }
    pub fn current(&self) -> &Tab<P> {
        &self.tabs[self.active]
    }
    pub fn focused(&self) -> &P {
        let t = self.current();
        &t.panes[t.side]
    }
    pub fn focused_mut(&mut self) -> &mut P {
        let t = &mut self.tabs[self.active];
        &mut t.panes[t.side]
    }
}

impl<P> Workspace<P> {
    pub fn position(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
    pub fn reorder(&mut self, id: TabId, delta: isize) {
        if let Some(i) = self.position(id) {
            let j = i.saturating_add_signed(delta).min(self.tabs.len() - 1);
            let active = self.current().id;
            self.tabs.swap(i, j);
            if self.tabs[i].id == active {
                self.active = i
            } else if self.tabs[j].id == active {
                self.active = j
            }
        }
    }
    pub fn close(&mut self, id: TabId) -> Option<Tab<P>> {
        if self.tabs.len() == 1 {
            return None;
        }
        let i = self.position(id)?;
        let removed = self.tabs.remove(i);
        self.active = (self.active - usize::from(i < self.active)).min(self.tabs.len() - 1);
        Some(removed)
    }
}
#[derive(Default, Clone, PartialEq, Eq)]
pub struct SavedPane {
    pub history: crate::NavigationHistory,
    pub options: crate::ViewOptions,
}
#[derive(Clone, PartialEq)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
    pub light: bool,
    pub preview: bool,
    pub preview_width: u16,
}
#[derive(Clone, PartialEq)]
pub struct SavedTab {
    pub panes: Vec<SavedPane>,
    pub side: usize,
    pub ratio: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    #[test]
    fn stable_order_and_last_tab_across_a_thousand_cycles() {
        let mut w = Workspace::new(PaneId(1));
        let mut last = 1;
        for _ in 0..1000 {
            let id = TabId(w.allocate());
            assert!(id.0 > last);
            last = id.0;
            let pane = PaneId(w.allocate());
            w.tabs.push(Tab {
                id,
                side: 0,
                panes: vec![pane],
                ratio: 0.5,
            });
            w.reorder(id, -1);
            assert_eq!(*w.focused(), PaneId(1));
            assert_eq!(w.close(id).unwrap().panes, [pane]);
            assert!(w.close(TabId(1)).is_none());
        }
    }
    #[test]
    fn independent_history_cursor_and_selection() {
        let mut w = Workspace::new((NavigationHistory::default(), SelectionState::default()));
        w.tabs[0].panes.push(Default::default());
        let path = Location("one".into());
        w.focused_mut().0.commit(Navigation::Open(path.clone()));
        let entry = std::sync::Arc::new(FileEntry {
            identity: None,
            id: EntryId("one/item".into()),
            name: "item".into(),
            kind: EntryKind::File,
            size: None,
            modified: None,
            hidden: false,
        });
        w.focused_mut().1.select(entry.clone(), false);
        w.tabs[0].side = 1;
        assert_eq!(w.focused().1.count(), 0);
        for i in 0..80 {
            w.focused_mut()
                .0
                .commit(Navigation::Open(Location(i.to_string().into())))
        }
        assert_eq!(w.focused().0.entries().0.len(), 32);
        w.tabs[0].side = 0;
        assert_eq!(w.focused().0.current(), Some(&path));
        assert!(w.focused().1.contains(&entry))
    }
}
