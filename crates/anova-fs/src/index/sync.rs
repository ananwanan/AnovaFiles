use super::*;
use rusqlite::OptionalExtension;
use std::collections::BTreeSet;

// A change record is only a hint. Re-read the final object for each path.
// Directory topology, aliases and uncertain records invalidate the entire
// batch. Dropping the transaction restores the last published generation.
impl Store {
    pub(super) fn reconcile(&mut self, root: &Root, paths: Vec<PathBuf>) -> Result<bool> {
        if root.generation == 0 || directory(&root.path)? != root.object {
            return Ok(false);
        }
        let tx = self.db.transaction()?;
        let mut count = 0;
        let mut touched = 0;
        for relative in paths.into_iter().collect::<BTreeSet<_>>() {
            let mut parent = 0;
            let mut path = root.path.clone();
            for name in relative.components() {
                let Component::Normal(name) = name else {
                    return Ok(false);
                };
                touched += 1;
                if touched > BATCH {
                    return Ok(false);
                }
                path.push(name);
                let key = native(name);
                let old=tx.query_row("SELECT id,attributes,volume,object FROM entries WHERE root=? AND scan_id=? AND parent=? AND native=?",
                    params![root.id,root.generation,parent,key],
                    |r|Ok((r.get::<_,i64>(0)?,r.get::<_,u32>(1)?,(r.get::<_,u32>(2)?,r.get::<_,i64>(3)? as u64)))).optional()?;
                let mut record = match fs::symlink_metadata(&path) {
                    Ok(m) => Some(Record::read(&path, m)?),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                    Err(e) => return Err(e.into()),
                };
                if let Some((id, attrs, object)) = old {
                    if attrs & 16 != 0 {
                        let Some(new) = record.take() else {
                            return Ok(false);
                        };
                        if new.kind != EntryKind::Directory || new.object != object {
                            return Ok(false);
                        }
                        tx.execute(
                            "UPDATE entries SET attributes=?,modified=? WHERE id=?",
                            params![
                                new.meta.file_attributes(),
                                i64::try_from(new.meta.last_write_time())?,
                                id
                            ],
                        )?;
                        parent = id;
                        continue;
                    }
                    if tx.query_row("SELECT count(*)>1 FROM entries WHERE root=? AND scan_id=? AND volume=? AND object=?",
                        params![root.id,root.generation,object.0,object.1 as i64],|r|r.get::<_,bool>(0))?{return Ok(false)}
                    tx.execute("DELETE FROM entries WHERE id=?", [id])?;
                    count -= 1;
                }
                if path != root.path.join(&relative) {
                    return Ok(false);
                }
                if let Some(new) = record {
                    if new.kind != EntryKind::File {
                        return Ok(false);
                    }
                    new.insert(
                        &mut *tx.prepare_cached(INSERT)?,
                        None,
                        root.id,
                        root.generation,
                        parent,
                    )?;
                    count += 1;
                }
            }
        }
        tx.execute("UPDATE roots SET files=files+?,synced=unixepoch(),state='ready',diagnostic='' WHERE id=?",
            params![count,root.id])?;
        tx.commit()?;
        Ok(true)
    }
}
