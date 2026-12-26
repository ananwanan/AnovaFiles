//! Private filename catalog. Only the index worker opens a writer.
//! Each search pins one WAL snapshot on the existing search lane.
mod listing;
mod query;
mod service;
mod sync;
pub use query::Provider;
pub use service::{Action, Event, Scan, Service, Snapshot};

use crate::windows::identity;
use anova_core::EntryKind;
use rusqlite::{Connection, OpenFlags, params};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime},
};

const VERSION: i64 = 3;
const MAX_ROOTS: usize = 32;
const BATCH: usize = 512;
// Publish an early recovery checkpoint, then amortize FULL synchronization
// over larger bounded transactions. Watch reconciliation retains its own cap.
const SCAN_BATCH: usize = 4096;
const MIGRATION: &str = "ALTER TABLE roots ADD COLUMN interrupted INTEGER NOT NULL DEFAULT 0;
    CREATE INDEX by_object ON entries(root,scan_id,volume,object);
    PRAGMA user_version=2;";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub fn location() -> Option<PathBuf> {
    crate::storage::data_directory().map(|p| p.join("Index").join("files.db"))
}
fn native(s: &OsStr) -> Vec<u8> {
    s.encode_wide().flat_map(u16::to_le_bytes).collect()
}
fn decode(bytes: Vec<u8>) -> Result<OsString> {
    if !bytes.len().is_multiple_of(2) {
        return Err("Invalid UTF-16 record".into());
    }
    Ok(OsString::from_wide(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|x| u16::from_le_bytes([x[0], x[1]]))
            .collect::<Vec<_>>(),
    ))
}
fn component(bytes: Vec<u8>) -> Result<OsString> {
    let s = decode(bytes)?;
    if Path::new(&s).file_name() != Some(&s) || s.encode_wide().any(|x| x == 0 || x == 58) {
        return Err("Invalid native component".into());
    }
    Ok(s)
}
fn filetime(t: i64) -> Result<SystemTime> {
    let epoch = SystemTime::UNIX_EPOCH
        .checked_sub(Duration::from_secs(11_644_473_600))
        .ok_or("Invalid epoch")?;
    let t = u64::try_from(t)?;
    epoch
        .checked_add(Duration::new(t / 10_000_000, (t % 10_000_000) as u32 * 100))
        .ok_or_else(|| "Invalid timestamp".into())
}
fn directory(path: &Path) -> Result<(u32, u64)> {
    crate::operations::local(path)?;
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Use a local absolute folder without parent traversal".into());
    }
    for p in path.ancestors() {
        if crate::classify(p, &fs::symlink_metadata(p)?).0 != EntryKind::Directory {
            return Err("A directory is unavailable or is a reparse point".into());
        }
    }
    Ok(identity(path)?)
}
#[derive(Clone, Debug)]
pub struct Root {
    pub id: i64,
    pub path: PathBuf,
    pub enabled: bool,
    pub state: String,
    pub diagnostic: String,
    pub files: u64,
    pub dirs: u64,
    pub synced: Option<i64>,
    pub interrupted: bool,
    generation: i64,
    object: (u32, u64),
}

fn roots(db: &Connection) -> Result<Vec<Root>> {
    let mut stmt=db.prepare("SELECT id,path,enabled,state,diagnostic,files,dirs,synced,generation,volume,object,interrupted FROM roots ORDER BY id LIMIT 33")?;
    let mut rows = stmt.query([])?;
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        if out.len() >= MAX_ROOTS {
            return Err("Too many indexed folders".into());
        }
        out.push(Root {
            id: row.get(0)?,
            path: decode(row.get(1)?)?.into(),
            enabled: row.get(2)?,
            state: row.get(3)?,
            diagnostic: row.get(4)?,
            files: u64::try_from(row.get::<_, i64>(5)?)?,
            dirs: u64::try_from(row.get::<_, i64>(6)?)?,
            synced: row.get(7)?,
            generation: row.get(8)?,
            object: (row.get(9)?, row.get::<_, i64>(10)? as u64),
            interrupted: row.get(11)?,
        })
    }
    Ok(out)
}
struct Store {
    db: Connection,
    path: PathBuf,
    // The kernel releases the writer lease on process termination.
    _lease: File,
}
impl Store {
    fn open(path: &Path) -> Result<Self> {
        let parent = path.parent().ok_or("Invalid index directory")?;
        fs::create_dir_all(parent)?;
        let lease = File::options()
            .share_mode(0)
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        let mut db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        db.busy_timeout(Duration::from_millis(800))?;
        db.execute_batch("PRAGMA trusted_schema=OFF;")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > VERSION {
            return Err("Newer index schema. Open with a newer AnovaFiles version".into());
        }
        if version == 0 {
            if db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
                r.get::<_, i64>(0)
            })? != 0
            {
                return Err("Unrecognized database. Preserve it before rebuilding".into());
            }
            db.execute_batch("PRAGMA auto_vacuum=INCREMENTAL;")?;
        }
        let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        if mode != "wal" {
            return Err("Index requires a local WAL-capable volume".into());
        }
        db.execute_batch(
            "PRAGMA synchronous=FULL; PRAGMA wal_autocheckpoint=2048; PRAGMA cache_size=-16384;",
        )?;
        let tx = db.transaction()?;
        if version == 0 {
            tx.execute_batch(include_str!("index/schema.sql"))?
        }
        if version < 2 {
            tx.execute_batch(MIGRATION)?
        }
        if version < 3 {
            // The external-content table stores postings only. Populate any
            // v2 rows in the same transaction as the schema change.
            tx.execute_batch(
                "CREATE VIRTUAL TABLE grams USING fts5(
                folded, content='entries',content_rowid='id',tokenize='trigram case_sensitive 1');
                INSERT INTO grams(grams) VALUES('rebuild');
                CREATE TRIGGER entries_added AFTER INSERT ON entries BEGIN
                    INSERT INTO grams(rowid,folded) VALUES(new.id,new.folded);
                END;
                CREATE TRIGGER entries_removed AFTER DELETE ON entries BEGIN
                    INSERT INTO grams(grams,rowid,folded) VALUES('delete',old.id,old.folded);
                END;
                PRAGMA user_version=3;",
            )?;
        }
        tx.execute_batch("UPDATE roots SET interrupted=(state IN ('scanning','checking') OR interrupted),
            diagnostic=CASE WHEN state='scanning' THEN 'Interrupted scan. Reconciling' ELSE diagnostic END,
            state='pending' WHERE enabled")?;
        tx.commit()?;
        Ok(Self {
            db,
            path: path.into(),
            _lease: lease,
        })
    }
    fn add(&self, path: &Path) -> Result<i64> {
        let object = directory(path)?;
        let all = roots(&self.db)?;
        if all.len() >= MAX_ROOTS {
            return Err("Maximum 32 indexed folders".into());
        }
        let canonical = fs::canonicalize(path)?;
        if canonical.starts_with(fs::canonicalize(
            self.path.parent().ok_or("No database folder")?,
        )?) {
            return Err("The private database folder cannot be indexed".into());
        }
        for root in all {
            if object == root.object
                || root.path.starts_with(path)
                || path.starts_with(&root.path)
                || fs::canonicalize(&root.path)
                    .is_ok_and(|p| p.starts_with(&canonical) || canonical.starts_with(p))
            {
                return Err("This folder overlaps an existing indexed folder".into());
            }
        }
        self.db.execute(
            "INSERT INTO roots(path,volume,object) VALUES(?,?,?)",
            params![native(path.as_os_str()), object.0, object.1 as i64],
        )?;
        Ok(self.db.last_insert_rowid())
    }
    fn set_state(&self, id: i64, state: &str, message: &str) -> Result<()> {
        self.db.execute(
            "UPDATE roots SET state=?,diagnostic=? WHERE id=?",
            params![state, message, id],
        )?;
        Ok(())
    }
    // Only unreachable generations are collected. A crash during collection
    // leaves the same work discoverable by the next writer.
    fn reclaim(&self, stop: impl Fn() -> bool) -> Result<()> {
        let mut stale=self.db.prepare("SELECT DISTINCT root,scan_id FROM entries WHERE (root,scan_id) NOT IN (SELECT id,generation FROM roots) LIMIT 1")?;
        while !stop() {
            use rusqlite::OptionalExtension;
            let Some((id, scan_id)) = stale
                .query_row([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
                .optional()?
            else {
                break;
            };
            while !stop() && self.db.execute("DELETE FROM entries WHERE id IN (SELECT id FROM entries WHERE root=? AND scan_id=? LIMIT 1024)",[id,scan_id])?>0 {}
        }
        self.db
            .execute_batch("PRAGMA incremental_vacuum(2048); PRAGMA wal_checkpoint(PASSIVE);")?;
        Ok(())
    }
    fn scan(
        &mut self,
        root: &Root,
        verify_watch: bool,
        mut progress: impl FnMut(u64, u64) -> bool,
    ) -> Result<()> {
        let result = self.build(root, verify_watch, &mut progress);
        if let Err(e) = &result {
            let state = if cancelled(e.as_ref()) {
                "cancelled"
            } else if directory(&root.path).ok() != Some(root.object) {
                "unavailable"
            } else {
                "incomplete"
            };
            self.set_state(root.id, state, &e.to_string())?;
        }
        result
    }
    fn build(
        &mut self,
        root: &Root,
        verify_watch: bool,
        progress: &mut impl FnMut(u64, u64) -> bool,
    ) -> Result<()> {
        if directory(&root.path)? != root.object {
            return Err("Indexed volume or folder has changed".into());
        }
        let scan_id:i64=self.db.query_row("UPDATE roots SET state='scanning', next_generation=next_generation+1 WHERE id=? AND enabled RETURNING next_generation-1",[root.id],|r|r.get(0))?;
        let mut stack = vec![(0, listing::Directory::open(&root.path, root.object)?)];
        let (mut files, mut dirs) = (0, 0);
        let mut batch = Vec::with_capacity(SCAN_BATCH);
        let mut next: i64 =
            self.db
                .query_row("SELECT coalesce(max(id),0) FROM entries", [], |r| r.get(0))?;
        while let Some((parent, dir)) = stack.last_mut() {
            let Some(mut rec) = dir.next_record()? else {
                stack.pop();
                continue;
            };
            let parent = *parent;
            // The common file case needs neither a full path nor a second open.
            let child = if rec.kind == EntryKind::Directory {
                let p = dir.path.join(&rec.name);
                if Some(p.as_path()) == self.path.parent() {
                    continue;
                }
                if stack.len() >= 128 {
                    return Err("Depth exceeds search limit".into());
                }
                let child = listing::Directory::open(&p, rec.object)?;
                // NTFS directory enumeration can lag child creation. Use the
                // same live handle for the timestamp, attributes and traversal.
                rec.modified = child.metadata.last_write_time();
                rec.created = child.metadata.creation_time();
                rec.attributes = child.metadata.file_attributes();
                Some(child)
            } else {
                None
            };
            next = next.checked_add(1).ok_or("Index capacity exceeded")?;
            if rec.kind.is_directory() {
                dirs += 1
            } else {
                files += 1
            }
            batch.push((next, parent, rec));
            if let Some(child) = child {
                stack.push((next, child));
            }
            if files + dirs == BATCH as u64 || batch.len() == SCAN_BATCH {
                save_batch(&mut self.db, root.id, scan_id, &mut batch, || {
                    progress(files, dirs)
                })?;
            }
            if (files + dirs) % 32 == 0 && !progress(files, dirs) {
                return Err(interrupted());
            }
        }
        save_batch(&mut self.db, root.id, scan_id, &mut batch, || {
            progress(files, dirs)
        })?;
        if !progress(files, dirs) {
            return Err(interrupted());
        }
        if directory(&root.path)? != root.object {
            return Err("Root replaced during scan".into());
        }
        self.db.execute("UPDATE roots SET generation=?,files=?,dirs=?,state=?,synced=unixepoch(),diagnostic='',interrupted=0 WHERE id=?",params![scan_id,i64::try_from(files)?,i64::try_from(dirs)?,if verify_watch{"checking"}else{"ready"},root.id])?;
        Ok(())
    }
}
fn interrupted() -> Box<dyn std::error::Error + Send + Sync> {
    io::Error::new(io::ErrorKind::Interrupted, "Cancelled").into()
}
fn cancelled(e: &(dyn std::error::Error + 'static)) -> bool {
    e.downcast_ref::<io::Error>()
        .is_some_and(|e| e.kind() == io::ErrorKind::Interrupted)
}
struct Record {
    name: OsString,
    kind: EntryKind,
    attributes: u32,
    bytes: u64,
    modified: u64,
    created: u64,
    object: (u32, u64),
}
impl Record {
    fn read(path: &Path, meta: fs::Metadata) -> Result<Self> {
        let name = path.file_name().ok_or("Missing filename")?.to_owned();
        let object = identity(path)?;
        if matches!(object.1, 0 | u64::MAX) {
            return Err("Unreliable file identity".into());
        }
        // NTFS directory enumeration can lag child creation until a handle
        // has opened the directory. Refresh its own timestamp at this boundary.
        let meta = if meta.is_dir() {
            fs::symlink_metadata(path)?
        } else {
            meta
        };
        Ok(Self {
            name,
            kind: crate::classify(path, &meta).0,
            attributes: meta.file_attributes(),
            bytes: meta.len(),
            modified: meta.last_write_time(),
            created: meta.creation_time(),
            object,
        })
    }
    fn insert(
        &self,
        stmt: &mut rusqlite::Statement<'_>,
        id: Option<i64>,
        root: i64,
        scan_id: i64,
        parent: i64,
    ) -> Result<()> {
        let ext = Path::new(&self.name)
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase());
        stmt.execute(params![
            id,
            root,
            scan_id,
            parent,
            native(&self.name),
            self.name.to_string_lossy().to_lowercase(),
            ext,
            self.object.0,
            self.object.1 as i64,
            self.attributes,
            (self.kind == EntryKind::File).then_some(i64::try_from(self.bytes)?),
            i64::try_from(self.modified)?,
            i64::try_from(self.created)?
        ])?;
        Ok(())
    }
}
const INSERT: &str = "INSERT INTO entries(id,root,scan_id,parent,native,folded,extension,volume,object,attributes,bytes,modified,created) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)";
fn save_batch(
    db: &mut Connection,
    root: i64,
    scan_id: i64,
    batch: &mut Vec<(i64, i64, Record)>,
    mut keep_running: impl FnMut() -> bool,
) -> Result<()> {
    if batch.is_empty() {
        return Ok(());
    }
    let tx = db.transaction()?;
    {
        let mut stmt = tx.prepare_cached(INSERT)?;
        for (i, (id, parent, rec)) in batch.drain(..).enumerate() {
            // Keep the old cancellation granularity during larger writes.
            // Dropping the transaction rolls back this entire batch.
            if i != 0 && i.is_multiple_of(BATCH) && !keep_running() {
                return Err(interrupted());
            }
            rec.insert(&mut stmt, Some(id), root, scan_id, parent)?
        }
    }
    tx.commit()?;
    Ok(())
}
#[cfg(test)]
mod tests;
