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
}
#[derive(Clone, PartialEq)]
pub struct SavedTab {
    pub panes: Vec<SavedPane>,
    pub side: usize,
    pub ratio: f32,
}
