use std::{error::Error, fmt};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Location {
    #[default]
    Home,
    Desktop,
    Downloads,
    Documents,
    Pictures,
}

impl Location {
    pub const ALL: [Self; 5] = [
        Self::Home,
        Self::Desktop,
        Self::Downloads,
        Self::Documents,
        Self::Pictures,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Desktop => "Desktop",
            Self::Downloads => "Downloads",
            Self::Documents => "Documents",
            Self::Pictures => "Pictures",
        }
    }

    pub fn parse(address: &str) -> Result<Self, DemoError> {
        let address = address.trim();
        let name = address.strip_prefix("demo:/").unwrap_or(address);
        Self::ALL
            .into_iter()
            .find(|location| location.name().eq_ignore_ascii_case(name))
            .ok_or(DemoError::UnknownLocation)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EntryId(usize);

#[derive(Clone, Copy, Debug)]
pub struct FileEntry {
    pub id: EntryId,
    pub name: &'static str,
    pub modified: &'static str,
    pub kind: &'static str,
    pub size: &'static str,
}

const fn entry(
    id: usize,
    name: &'static str,
    modified: &'static str,
    kind: &'static str,
    size: &'static str,
) -> FileEntry {
    FileEntry {
        id: EntryId(id),
        name,
        modified,
        kind,
        size,
    }
}

const FIXTURE: [(Location, FileEntry); 12] = [
    (
        Location::Desktop,
        entry(
            0,
            "Workspace notes.txt",
            "2026-11-28",
            "Text document",
            "8 KB",
        ),
    ),
    (
        Location::Desktop,
        entry(1, "Launch checklist.md", "2026-11-26", "Markdown", "12 KB"),
    ),
    (
        Location::Downloads,
        entry(
            2,
            "Reference package.zip",
            "2026-11-28",
            "ZIP archive",
            "4.2 MB",
        ),
    ),
    (
        Location::Downloads,
        entry(
            3,
            "Workshop agenda.pdf",
            "2026-11-24",
            "PDF document",
            "384 KB",
        ),
    ),
    (
        Location::Downloads,
        entry(4, "Sample data.csv", "2026-11-22", "CSV document", "96 KB"),
    ),
    (
        Location::Documents,
        entry(
            5,
            "Design brief.pdf",
            "2026-11-27",
            "PDF document",
            "1.8 MB",
        ),
    ),
    (
        Location::Documents,
        entry(6, "Meeting notes.md", "2026-11-26", "Markdown", "24 KB"),
    ),
    (
        Location::Documents,
        entry(
            7,
            "Project timeline.csv",
            "2026-11-25",
            "CSV document",
            "72 KB",
        ),
    ),
    (
        Location::Documents,
        entry(
            8,
            "Quarterly report.pdf",
            "2026-11-21",
            "PDF document",
            "640 KB",
        ),
    ),
    (
        Location::Pictures,
        entry(9, "Coastline.jpg", "2026-11-27", "JPEG image", "5.1 MB"),
    ),
    (
        Location::Pictures,
        entry(10, "Color studies.png", "2026-11-25", "PNG image", "2.3 MB"),
    ),
    (
        Location::Pictures,
        entry(
            11,
            "Mountain light.jpg",
            "2026-11-23",
            "JPEG image",
            "6.4 MB",
        ),
    ),
];

pub fn demo_entries(location: Location, query: &str) -> Vec<FileEntry> {
    let query = query.trim().to_lowercase();
    FIXTURE
        .iter()
        .filter_map(|(folder, entry)| {
            ((location == Location::Home || location == *folder)
                && (query.is_empty() || entry.name.to_lowercase().contains(&query)))
            .then_some(*entry)
        })
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum DemoError {
    UnknownLocation,
    EntryUnavailable(EntryId),
}

impl fmt::Display for DemoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLocation => {
                formatter.write_str("Enter Home, Desktop, Downloads, Documents, or Pictures.")
            }
            Self::EntryUnavailable(id) => write!(
                formatter,
                "Demo entry {} is outside the current view.",
                id.0
            ),
        }
    }
}

impl Error for DemoError {}

#[derive(Clone)]
pub enum Command {
    ToggleTheme,
    Open(Location),
    Back,
    Forward,
    Parent,
    Filter(String),
    Select(EntryId),
    MoveSelection(isize),
    ClearSelection,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Event {
    ThemeChanged,
    ViewChanged,
    SelectionChanged,
    Unchanged,
}

pub struct Browser {
    pub theme: ThemeMode,
    history: Vec<Location>,
    cursor: usize,
    query: String,
    entries: Vec<FileEntry>,
    selected: Option<EntryId>,
    generation: u64,
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            theme: ThemeMode::default(),
            history: vec![Location::Home],
            cursor: 0,
            query: String::new(),
            entries: demo_entries(Location::Home, ""),
            selected: None,
            generation: 0,
        }
    }
}

impl Browser {
    pub fn location(&self) -> Location {
        self.history[self.cursor]
    }
    pub fn can_back(&self) -> bool {
        self.cursor > 0
    }
    pub fn can_forward(&self) -> bool {
        self.cursor + 1 < self.history.len()
    }
    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }
    pub fn selected(&self) -> Option<EntryId> {
        self.selected
    }
    pub fn selected_index(&self) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| Some(entry.id) == self.selected)
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn query(&self) -> &str {
        &self.query
    }

    fn rebuild_view(&mut self) -> Event {
        self.generation = self.generation.wrapping_add(1);
        self.entries = demo_entries(self.location(), self.query());
        if self.selected_index().is_none() {
            self.selected = None;
        }
        Event::ViewChanged
    }

    pub fn apply(&mut self, command: Command) -> Result<Event, DemoError> {
        match command {
            Command::ToggleTheme => {
                self.theme = match self.theme {
                    ThemeMode::Dark => ThemeMode::Light,
                    ThemeMode::Light => ThemeMode::Dark,
                };
                return Ok(Event::ThemeChanged);
            }
            Command::Open(location) if location != self.location() => {
                self.history.truncate(self.cursor + 1);
                self.history.push(location);
                self.cursor += 1;
            }
            Command::Parent if self.location() != Location::Home => {
                return self.apply(Command::Open(Location::Home));
            }
            Command::Back if self.can_back() => self.cursor -= 1,
            Command::Forward if self.can_forward() => self.cursor += 1,
            Command::Filter(query) if query != self.query => {
                self.query = query;
                return Ok(self.rebuild_view());
            }
            Command::Select(id) if !self.entries.iter().any(|entry| entry.id == id) => {
                return Err(DemoError::EntryUnavailable(id));
            }
            Command::Select(id) => return Ok(self.select(Some(id))),
            Command::MoveSelection(delta) if !self.entries.is_empty() => {
                let last = self.entries.len() - 1;
                let index = self
                    .selected_index()
                    .map_or(if delta < 0 { last } else { 0 }, |index| {
                        index.saturating_add_signed(delta).min(last)
                    });
                return Ok(self.select(Some(self.entries[index].id)));
            }
            Command::ClearSelection => return Ok(self.select(None)),
            _ => return Ok(Event::Unchanged),
        }
        self.selected = None;
        Ok(self.rebuild_view())
    }

    fn select(&mut self, selected: Option<EntryId>) -> Event {
        if self.selected == selected {
            return Event::Unchanged;
        }
        self.selected = selected;
        Event::SelectionChanged
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_dark_home_with_deterministic_entries() {
        let state = Browser::default();
        assert_eq!(state.theme, ThemeMode::Dark);
        assert_eq!(state.location(), Location::Home);
        assert_eq!(state.entries().len(), 12);
        assert_eq!(state.selected(), None);
    }

    #[test]
    fn toggles_theme_in_both_directions() -> Result<(), DemoError> {
        let mut state = Browser::default();
        assert_eq!(state.apply(Command::ToggleTheme)?, Event::ThemeChanged);
        assert_eq!(state.theme, ThemeMode::Light);
        state.apply(Command::ToggleTheme)?;
        assert_eq!(state.theme, ThemeMode::Dark);
        Ok(())
    }

    #[test]
    fn navigates_history_and_discards_forward_branch() -> Result<(), DemoError> {
        let mut state = Browser::default();
        assert_eq!(state.apply(Command::Back)?, Event::Unchanged);
        state.apply(Command::Open(Location::Desktop))?;
        state.apply(Command::Back)?;
        state.apply(Command::Forward)?;
        assert_eq!(state.location(), Location::Desktop);
        state.apply(Command::Back)?;
        state.apply(Command::Open(Location::Pictures))?;
        assert!(!state.can_forward());
        state.apply(Command::Parent)?;
        assert_eq!(state.location(), Location::Home);
        assert_eq!(state.generation(), 6);
        Ok(())
    }

    #[test]
    fn selection_moves_and_clamps_then_clears() -> Result<(), DemoError> {
        let mut state = Browser::default();
        state.apply(Command::MoveSelection(1))?;
        assert_eq!(state.selected_index(), Some(0));
        state.apply(Command::MoveSelection(100))?;
        assert_eq!(state.selected_index(), Some(11));
        state.apply(Command::ClearSelection)?;
        assert_eq!(state.selected(), None);
        Ok(())
    }

    #[test]
    fn filter_preserves_visible_selection_and_clears_hidden_selection() -> Result<(), DemoError> {
        let mut state = Browser::default();
        state.apply(Command::Select(EntryId(5)))?;
        state.apply(Command::Filter("DESIGN".into()))?;
        assert_eq!(state.selected(), Some(EntryId(5)));
        assert_eq!(state.entries().len(), 1);
        state.apply(Command::Filter("missing".into()))?;
        assert!(state.entries().is_empty());
        assert_eq!(state.selected(), None);
        assert_eq!(state.apply(Command::MoveSelection(1))?, Event::Unchanged);
        Ok(())
    }

    #[test]
    fn invalid_location_and_selection_return_typed_errors() -> Result<(), DemoError> {
        let mut state = Browser::default();
        assert_eq!(Location::parse(" demo:/pictures "), Ok(Location::Pictures));
        assert_eq!(Location::parse("C:/"), Err(DemoError::UnknownLocation));
        state.apply(Command::Open(Location::Downloads))?;
        assert_eq!(
            state.apply(Command::Select(EntryId(0))),
            Err(DemoError::EntryUnavailable(EntryId(0)))
        );
        assert_eq!(state.selected(), None);
        Ok(())
    }
}
