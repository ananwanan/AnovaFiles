use super::*;
use anova_core::{EntryId, FileEntry, search::*};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub struct Provider {
    pub(super) path: PathBuf,
    pub(super) live: Arc<AtomicBool>,
}
impl SearchProvider for Provider {
    fn capabilities(&self) -> SearchCapabilities {
        SearchCapabilities {
            recursive: true,
            indexed: true,
        }
    }
    fn run(&self, q: &SearchQuery, s: &mut dyn SearchSink) -> std::result::Result<(), SearchError> {
        let (SearchScope::Directory(scope) | SearchScope::Tree(scope)) = &q.scope;
        let err =
            |e: String| SearchError::new("Local index", Some(scope.clone()), io::Error::other(e));
        q.validate().map_err(|e| err(e.into()))?;
        if matches!(q.options.strategy, Strategy::Automatic | Strategy::Index) {
            let mut started = false;
            match self.search(q, s, scope, &mut started) {
                Ok(()) => return Ok(()),
                Err(e) if started || q.options.strategy == Strategy::Index => {
                    return Err(err(e.to_string()));
                }
                Err(e) => s.source(format!("Recursive · {e}")),
            }
        }
        crate::recursive::Recursive.run(q, s)
    }
}
fn connection(path: &Path, sink: &dyn SearchSink) -> Result<Connection> {
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_millis(250))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; BEGIN")?;
    if let Some(flag) = sink.cancellation() {
        db.progress_handler(2048, Some(move || flag.load(Ordering::Relaxed)))?;
    }
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != VERSION {
        return Err("Index schema unavailable".into());
    }
    Ok(db)
}
pub(super) fn sql(q: &SearchQuery) -> (String, Vec<String>) {
    let mut sql="SELECT parent,native,attributes,bytes,modified,volume,object FROM entries WHERE root=? AND scan_id=?".to_string();
    let mut args = vec![];
    if let Some(ext) = &q.options.extension {
        sql.push_str(" AND extension=?");
        args.push(ext.trim_start_matches('.').to_lowercase());
    }
    let folded = q.pattern.to_lowercase();
    // The shared Rust matcher remains authoritative. Case-sensitive Unicode
    // matching cannot safely prefilter a context-dependent lowercase mapping.
    if !q.options.case_sensitive && !folded.is_empty() {
        if !q.options.wildcard {
            if folded.chars().take(3).count() == 3 && !folded.contains('\0') {
                // CROSS JOIN keeps the streaming FTS cursor outermost. Each
                // posting costs a rowid lookup, without materializing all hits.
                sql = sql.replace(
                    " FROM entries WHERE",
                    " FROM grams CROSS JOIN entries ON entries.id=grams.rowid WHERE",
                );
                sql.push_str(" AND grams MATCH ?");
                args.push(format!("\"{}\"", folded.replace('"', "\"\"")));
            } else {
                sql.push_str(" AND instr(folded,?)>0");
                args.push(folded);
            }
        } else if !folded.contains(['*', '?']) {
            sql.push_str(" AND folded=?");
            args.push(folded);
        } else {
            let prefix = folded.split(['*', '?', '[']).next().unwrap_or_default();
            if !prefix.is_empty() {
                sql.push_str(" AND folded GLOB ?");
                args.push(format!("{prefix}*"));
            }
        }
    }
    (sql, args)
}
struct Parents<'a> {
    stmt: rusqlite::Statement<'a>,
    root: &'a Root,
    scope: &'a Path,
    cache: HashMap<i64, (PathBuf, bool)>,
}
impl Parents<'_> {
    fn get(&mut self, mut id: i64) -> Result<(PathBuf, bool)> {
        let mut tail = vec![];
        let (mut p, mut hidden) = loop {
            if id == 0 {
                break (self.root.path.clone(), false);
            }
            if let Some(v) = self.cache.get(&id) {
                break v.clone();
            }
            if tail.len() >= 128 {
                return Err("Invalid parent chain".into());
            }
            let (next, bytes, attrs) = self
                .stmt
                .query_row([id, self.root.id, self.root.generation], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get::<_, u32>(2)?))
                })?;
            tail.push((id, component(bytes)?, attrs & 2 != 0));
            id = next;
        };
        for (id, name, h) in tail.into_iter().rev() {
            p.push(name);
            hidden = (hidden || h) && p != self.scope;
            if self.cache.len() >= 256 {
                self.cache.clear()
            }
            self.cache.insert(id, (p.clone(), hidden));
        }
        Ok((p, hidden))
    }
}
impl Provider {
    fn search(
        &self,
        q: &SearchQuery,
        s: &mut dyn SearchSink,
        scope: &Path,
        started: &mut bool,
    ) -> Result<()> {
        if !self.live.load(Ordering::Acquire) {
            return Err("Index offline or starting".into());
        }
        let db = connection(&self.path, s)?;
        let root = roots(&db)?
            .into_iter()
            .find(|r| scope.starts_with(&r.path))
            .ok_or("Outside indexed folders")?;
        if !root.enabled || root.state != "ready" || root.generation == 0 {
            return Err(format!("Index {} · {}", root.state, root.diagnostic).into());
        }
        if directory(&root.path)? != root.object {
            return Err("Indexed folder unavailable or replaced".into());
        }
        directory(scope)?;
        let check = crate::recursive::matcher(q);
        let (sql, args) = sql(q);
        let mut stmt = db.prepare(&sql)?;
        let (id, scan_id) = (root.id.to_string(), root.generation.to_string());
        let mut rows = stmt.query(rusqlite::params_from_iter(
            [&id, &scan_id].into_iter().chain(args.iter()),
        ))?;
        let mut parents = Parents {
            root: &root,
            scope,
            cache: HashMap::new(),
            stmt: db.prepare(
                "SELECT parent,native,attributes FROM entries WHERE id=? AND root=? AND scan_id=?",
            )?,
        };
        s.source(format!("SQLite · indexed snapshot #{}", root.generation));
        while !s.cancelled() {
            let Some(row) = rows.next()? else { break };
            let attr = row.get::<_, u32>(2)?;
            let kind = match (attr & 16 != 0, attr & 1024 != 0) {
                (true, true) => EntryKind::DirectoryLink,
                (true, false) => EntryKind::Directory,
                (false, true) => EntryKind::Link,
                _ => EntryKind::File,
            };
            let mut file = FileEntry {
                name: component(row.get(1)?)?,
                id: EntryId(PathBuf::new()),
                kind,
                hidden: attr & 2 != 0,
                size: row
                    .get::<_, Option<i64>>(3)?
                    .map(u64::try_from)
                    .transpose()?,
                modified: Some(filetime(row.get(4)?)?),
                identity: Some((row.get(5)?, row.get::<_, i64>(6)? as u64)),
            };
            let candidate = if (!file.hidden || q.options.hidden) && check(&file) {
                let (mut parent, hidden) = parents.get(row.get(0)?)?;
                if (q.options.hidden || !hidden)
                    && match q.scope {
                        SearchScope::Tree(_) => parent.starts_with(scope),
                        SearchScope::Directory(_) => parent == scope,
                    }
                {
                    parent.push(&file.name);
                    file.id = EntryId(parent);
                    Some(file)
                } else {
                    None
                }
            } else {
                None
            };
            *started = true;
            if !s.visit(Ok(candidate)) {
                break;
            }
        }
        Ok(())
    }
}
