//! Opt-in read-only diagnostics for checking an unpacked application.
use anova_fs::archive::Snapshot;
use std::{error::Error, io, path::PathBuf};

pub(super) fn check() -> Result<(), Box<dyn Error>> {
    let path = anova_fs::index::location().ok_or("No profile directory")?;
    // Never create, migrate, or enrol a root in the user's real index.
    let db = rusqlite::Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE VIRTUAL TABLE probe USING fts5(name, tokenize='trigram');
         INSERT INTO probe VALUES ('AnovaFiles');",
    )?;
    let version: String = db.query_row(
        "SELECT sqlite_version() FROM probe WHERE name MATCH 'nova'",
        [],
        |row| row.get(0),
    )?;
    println!("SQLite {version} FTS5");
    println!("Index {}", path.display());
    for path in std::env::args_os().skip(2).map(PathBuf::from) {
        let catalog = Snapshot::open(&path, || false)
            .map_err(|e| io::Error::other(format!("Archive open: {e:?}")))?;
        let ordinal = catalog
            .details
            .iter()
            .position(|entry| !entry.name.ends_with('/'))
            .ok_or("No file in archive")?;
        let data = catalog
            .preview(ordinal, None, || false)
            .map_err(|e| io::Error::other(format!("Member preview: {e:?}")))?;
        println!(
            "{:?} {} bytes CRC32 {:08x}",
            catalog.format,
            data.len(),
            crc32fast::hash(&data)
        );
    }
    Ok(())
}
