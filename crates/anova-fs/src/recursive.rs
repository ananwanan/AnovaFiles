use crate::classify;
use anova_core::{EntryKind, FileEntry, search::*};
use std::{fs, io, path::Path};

pub struct Recursive;
fn wildcard(pattern: &[char], text: &str) -> bool {
    let chars: Vec<_> = text.chars().collect();
    let (mut i, mut j, mut star, mut retry) = (0, 0, None, 0);
    while j < chars.len() {
        if pattern.get(i) == Some(&'*') {
            i += 1;
            star = Some(i);
            retry = j
        } else if pattern.get(i).is_some_and(|c| *c == '?' || *c == chars[j]) {
            i += 1;
            j += 1
        } else if let Some(next) = star {
            retry += 1;
            j = retry;
            i = next
        } else {
            return false;
        }
    }
    pattern[i..].iter().all(|c| *c == '*')
}
fn fold(s: &str, o: &SearchOptions) -> String {
    if o.case_sensitive {
        s.to_owned()
    } else {
        s.to_lowercase()
    }
}
pub(crate) fn matcher(q: &SearchQuery) -> impl Fn(&FileEntry) -> bool + '_ {
    let o = &q.options;
    let pat = fold(&q.pattern, o);
    let glob: Vec<_> = pat.chars().collect();
    let ext = o
        .extension
        .as_ref()
        .map(|e| fold(e.trim_start_matches('.'), o));
    move |f: &FileEntry| {
        if o.directories.is_some_and(|d| d != f.kind.is_directory())
            || o.min_size.is_some_and(|v| f.size.is_none_or(|x| x < v))
            || o.max_size.is_some_and(|v| f.size.is_none_or(|x| x > v))
            || o.after.is_some_and(|v| f.modified.is_none_or(|x| x < v))
            || o.before.is_some_and(|v| f.modified.is_none_or(|x| x > v))
            || ext.as_ref().is_some_and(|e| {
                Path::new(&f.name)
                    .extension()
                    .is_none_or(|x| fold(&x.to_string_lossy(), o) != *e)
            })
        {
            return false;
        }
        if pat.is_empty() {
            return true;
        }
        let name = fold(&f.name.to_string_lossy(), o);
        if o.wildcard {
            wildcard(&glob, &name)
        } else {
            name.contains(&pat)
        }
    }
}
fn open(path: &Path) -> Result<fs::ReadDir, SearchError> {
    let check = || {
        let m = fs::symlink_metadata(path)?;
        if !path.is_absolute() || classify(path, &m).0 != EntryKind::Directory {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        fs::read_dir(path)
    };
    check().map_err(|e| SearchError::new("Open search directory", Some(path.into()), e))
}
impl SearchProvider for Recursive {
    fn capabilities(&self) -> SearchCapabilities {
        SearchCapabilities {
            recursive: true,
            indexed: false,
        }
    }
    fn run(&self, q: &SearchQuery, s: &mut dyn SearchSink) -> Result<(), SearchError> {
        let (root, recursive) = match &q.scope {
            SearchScope::Tree(p) => (p, true),
            SearchScope::Directory(p) => (p, false),
        };
        let o = &q.options;
        if let Err(reason) = q.validate() {
            return Err(SearchError::new(
                reason,
                Some(root.clone()),
                io::ErrorKind::InvalidInput.into(),
            ));
        }
        let matches = matcher(q);
        let mut stack = vec![(root.clone(), open(root)?)];
        // IPC is opt-in. Hints influence ordering only, never path construction.
        #[cfg(windows)]
        let hints = if recursive
            && !o.wildcard
            && (o.strategy == Strategy::Everything
                || (o.strategy == Strategy::Automatic
                    && std::env::var_os("ANOVA_EVERYTHING").as_deref()
                        == Some(std::ffi::OsStr::new("1"))))
        {
            crate::windows::everything::hints(root, &q.pattern, s).unwrap_or_default()
        } else {
            Default::default()
        };
        #[cfg(not(windows))]
        let hints = std::collections::HashSet::<std::ffi::OsString>::new();
        if o.strategy == Strategy::Everything {
            s.source(
                if hints.is_empty() {
                    "Recursive · no Everything hints"
                } else {
                    "Recursive · Everything hints"
                }
                .into(),
            );
        }
        let mut deferred = std::collections::VecDeque::<std::path::PathBuf>::new();
        while !stack.is_empty() {
            let depth = stack.len();
            let Some((parent, dir)) = stack.last_mut() else {
                break;
            };
            if s.cancelled() {
                break;
            }
            let Some(item) = dir.next() else {
                if depth == 1
                    && let Some(path) = deferred.pop_front()
                {
                    match open(&path) {
                        Ok(dir) => stack.push((path, dir)),
                        Err(e) => {
                            if !s.visit(Err(e)) {
                                break;
                            }
                        }
                    }
                    continue;
                }
                stack.pop();
                continue;
            };
            let item = item
                .map_err(|e| SearchError::new("Enumerate", Some(parent.clone()), e))
                .and_then(crate::read_entry);
            let f = match item {
                Ok(f) => f,
                Err(e) => {
                    if !s.visit(Err(e)) {
                        break;
                    }
                    continue;
                }
            };
            let visible = o.hidden || !f.hidden;
            let descend =
                (visible && recursive && f.kind == EntryKind::Directory).then(|| f.id.0.clone());
            let result =
                if visible && f.modified.is_none() && (o.after.is_some() || o.before.is_some()) {
                    Err(SearchError::new(
                        "Missing modification time",
                        Some(f.id.0),
                        io::ErrorKind::InvalidData.into(),
                    ))
                } else {
                    Ok((visible && matches(&f)).then_some(f))
                };
            if !s.visit(result) || s.cancelled() {
                break;
            }
            if let Some(path) = descend {
                if depth == 1
                    && !hints.is_empty()
                    && deferred.len() < 128
                    && path.file_name().is_some_and(|n| !hints.contains(n))
                {
                    deferred.push_back(path);
                    continue;
                }
                if stack.len() >= 128 {
                    if !s.visit(Err(SearchError::new(
                        "Depth limit",
                        Some(path),
                        io::ErrorKind::Unsupported.into(),
                    ))) {
                        break;
                    }
                    continue;
                }
                match open(&path) {
                    Ok(dir) => stack.push((path, dir)),
                    Err(e) => {
                        if !s.visit(Err(e)) {
                            break;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
