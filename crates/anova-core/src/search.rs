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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Strategy {
    #[default]
    Automatic,
    Index,
    Recursive,
    Everything,
}
#[derive(Default)]
pub struct SearchOptions {
    pub strategy: Strategy,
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
    pub source: String,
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
    fn source(&mut self, _source: String) {}
    fn cancellation(&self) -> Option<Arc<std::sync::atomic::AtomicBool>> {
        None
    }
    fn cancelled(&self) -> bool;
    /// Return false to end traversal immediately.
    fn visit(&mut self, item: Result<Option<FileEntry>, SearchError>) -> bool;
}
pub trait SearchProvider: Send + 'static {
    fn capabilities(&self) -> SearchCapabilities;
    fn run(&self, query: &SearchQuery, sink: &mut dyn SearchSink) -> Result<(), SearchError>;
}

impl SearchQuery {
    /// Validate before replacing a running query and at the provider boundary.
    pub fn validate(&self) -> Result<(), &'static str> {
        let (SearchScope::Tree(root) | SearchScope::Directory(root)) = &self.scope;
        let o = &self.options;
        if !root.is_absolute() {
            return Err("Use an absolute root");
        }
        if self.pattern.len() > 1024 {
            return Err("Filename pattern exceeds 1024 UTF-8 bytes");
        }
        if let Some(ext) = &o.extension {
            if ext.len() > 255 {
                return Err("Extension exceeds 255 UTF-8 bytes");
            }
            let suffix = ext.strip_prefix('.').unwrap_or(ext);
            if suffix.is_empty() || suffix.contains(['.', '/', '\\', '*', '?']) {
                return Err("Enter one extension, such as txt or .txt");
            }
        }
        if o.min_size.zip(o.max_size).is_some_and(|(a, b)| a > b) {
            return Err("Min bytes exceeds Max bytes");
        }
        if o.after.zip(o.before).is_some_and(|(a, b)| a > b) {
            return Err("From date is later than To date");
        }
        Ok(())
    }
}

#[test]
fn validate_search_before_submission() {
    let mut q = SearchQuery {
        scope: SearchScope::Tree(std::env::temp_dir()),
        pattern: String::new(),
        options: Default::default(),
    };
    for ext in ["", ".", "..txt", "tar.gz", "*.rs", "a/b"] {
        q.options.extension = Some(ext.into());
        assert!(q.validate().is_err());
    }
    q.options.extension = Some(".txt".into());
    q.options.min_size = Some(2);
    q.options.max_size = Some(1);
    assert!(q.validate().is_err());
    q.options.max_size = Some(2);
    q.options.after = Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1));
    q.options.before = Some(SystemTime::UNIX_EPOCH);
    assert!(q.validate().is_err());
    q.options.before = q.options.after;
    assert!(q.validate().is_ok());
    q.pattern = "é".repeat(513);
    assert!(q.validate().is_err());
}
