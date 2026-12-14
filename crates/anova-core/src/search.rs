use crate::{FileEntry, FilesystemError};
use std::{path::PathBuf, sync::Arc, time::SystemTime};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchId(pub u64);
pub struct SearchQuery {
    pub scope: SearchScope,
    pub pattern: String,
    pub options: SearchOptions,
}
pub enum SearchScope {
    Directory(PathBuf),
    Tree(PathBuf),
}
#[derive(Default)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub wildcard: bool,
    pub extension: Option<String>,
    pub directories: Option<bool>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub after: Option<SystemTime>,
    pub before: Option<SystemTime>,
    pub hidden: bool,
}
pub struct SearchCapabilities {
    pub recursive: bool,
    pub indexed: bool,
}
pub type SearchHit = Arc<FileEntry>;
#[derive(Default, Debug, Clone, Copy)]
pub struct SearchProgress {
    pub scanned: u64,
    pub matched: u64,
    pub errors: u64,
    pub stored: usize,
    pub bytes: usize,
}
#[derive(Default, Debug)]
pub struct SearchSummary {
    pub progress: SearchProgress,
    pub truncated: bool,
    pub first_error: Option<SearchError>,
}
pub type SearchError = FilesystemError;
pub enum SearchEvent {
    Batch(Vec<SearchHit>, SearchProgress),
    Finished(Result<SearchSummary, SearchError>),
}
pub trait SearchSink {
    fn cancelled(&self) -> bool;
    /// Return false to end traversal immediately.
    fn visit(&mut self, item: Result<Option<FileEntry>, SearchError>) -> bool;
}
pub trait SearchProvider: Send + 'static {
    fn capabilities(&self) -> SearchCapabilities;
    fn run(&self, query: &SearchQuery, sink: &mut dyn SearchSink) -> Result<(), SearchError>;
}
