use crate::Location;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RequestId(u64);

impl RequestId {
    pub fn advance(&mut self) -> Self {
        self.0 += 1;
        *self
    }
}

#[derive(Clone, Debug)]
pub enum Navigation {
    Open(Location),
    Back,
    Forward,
    Refresh,
}

#[derive(Default, Clone, PartialEq, Eq)]
pub struct NavigationHistory {
    entries: Vec<Location>,
    cursor: usize,
}

impl NavigationHistory {
    pub fn entries(&self) -> (&[Location], usize) {
        (&self.entries, self.cursor)
    }
    pub fn restore(entries: Vec<Location>, cursor: usize) -> Option<Self> {
        (cursor < entries.len().max(1) && entries.len() <= 32).then_some(Self { entries, cursor })
    }
    pub fn current(&self) -> Option<&Location> {
        self.entries.get(self.cursor)
    }

    pub fn target<'a>(&'a self, navigation: &'a Navigation) -> Option<&'a Location> {
        match navigation {
            Navigation::Open(location) => Some(location),
            Navigation::Back => self.cursor.checked_sub(1).and_then(|i| self.entries.get(i)),
            Navigation::Forward => self.entries.get(self.cursor + 1),
            Navigation::Refresh => self.current(),
        }
    }

    pub fn commit(&mut self, navigation: Navigation) {
        match navigation {
            Navigation::Open(location) if self.current() != Some(&location) => {
                self.entries.truncate(self.cursor + 1);
                self.entries.push(location);
                if self.entries.len() > 32 {
                    self.entries.remove(0);
                }
                self.cursor = self.entries.len() - 1;
            }
            Navigation::Back if self.target(&Navigation::Back).is_some() => self.cursor -= 1,
            Navigation::Forward if self.target(&Navigation::Forward).is_some() => self.cursor += 1,
            _ => {}
        }
    }
}

#[derive(Default)]
pub enum LoadState {
    #[default]
    Idle,
    Loading,
    Ready,
    Partial {
        count: usize,
        detail: String,
    },
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_only_validated_transitions_and_truncates_forward() {
        let mut history = NavigationHistory::default();
        let open = |name: &str| Navigation::Open(Location(name.into()));
        history.commit(open("home"));
        history.commit(open("downloads"));
        history.commit(Navigation::Back);
        assert_eq!(
            history.target(&Navigation::Forward),
            Some(&Location("downloads".into()))
        );
        history.commit(Navigation::Forward);
        assert_eq!(history.current(), Some(&Location("downloads".into())));
        history.commit(Navigation::Back);
        history.commit(open("pictures"));
        assert!(history.target(&Navigation::Forward).is_none());
    }
}
