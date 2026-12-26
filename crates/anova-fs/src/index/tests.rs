use super::*;
use anova_core::{FileEntry, search::*};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};
use tempfile::TempDir;
struct Fixture {
    store: Store,
    dir: TempDir,
    root: PathBuf,
}
impl Fixture {
    fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("data");
        fs::create_dir(&root)?;
        let store = Store::open(&dir.path().join("index/files.db"))?;
        store.add(&root)?;
        Ok(Self { store, dir, root })
    }
    fn current(&self) -> Result<Root> {
        Ok(roots(&self.store.db)?.remove(0))
    }
    fn scan(&mut self) -> Result<()> {
        self.store.scan(&self.current()?, false, |_, _| true)
    }
    fn provider(&self) -> Provider {
        Provider {
            path: self.store.path.clone(),
            live: Arc::new(AtomicBool::new(true)),
        }
    }
    fn query(&self, pattern: &str) -> SearchQuery {
        SearchQuery {
            scope: SearchScope::Tree(self.root.clone()),
            pattern: pattern.into(),
            options: SearchOptions {
                strategy: Strategy::Index,
                ..Default::default()
            },
        }
    }
}
#[derive(Default)]
struct Hits {
    items: Vec<FileEntry>,
    first: Option<Instant>,
    source: String,
}
impl SearchSink for Hits {
    fn source(&mut self, s: String) {
        self.source = s
    }
    fn cancelled(&self) -> bool {
        false
    }
    fn visit(&mut self, item: std::result::Result<Option<FileEntry>, SearchError>) -> bool {
        if let Some(file) = item.unwrap() {
            self.first.get_or_insert_with(Instant::now);
            self.items.push(file);
        }
        true
    }
}
fn run(p: &impl SearchProvider, q: &SearchQuery) -> Result<Hits> {
    let mut hits = Hits::default();
    p.run(q, &mut hits)?;
    hits.items.sort_by(|a, b| a.id.0.cmp(&b.id.0));
    Ok(hits)
}
fn compare(f: &Fixture, q: &SearchQuery) -> Result<Hits> {
    let a = run(&f.provider(), q)?;
    let b = run(&crate::recursive::Recursive, q)?;
    assert_eq!(a.items, b.items);
    for (x, y) in a.items.iter().zip(&b.items) {
        assert_eq!(
            (x.kind, x.size, x.modified, x.hidden),
            (y.kind, y.size, y.modified, y.hidden),
            "comparison for {:?}",
            x.name
        );
        assert!(x.identity.is_some());
    }
    Ok(a)
}
#[test]
fn migration_reopen_interrupted_and_newer_schema() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db/files.db");
    fs::create_dir(dir.path().join("db"))?;
    let db = Connection::open(&path)?;
    db.execute_batch(include_str!("schema.sql"))?;
    drop(db);
    let store = Store::open(&path)?;
    let root = dir.path().join("root");
    fs::create_dir(&root)?;
    let id = store.add(&root)?;
    store.set_state(id, "scanning", "")?;
    {
        let tx = store.db.unchecked_transaction()?;
        tx.execute("DELETE FROM roots", [])?;
    }
    assert!(Store::open(&path).is_err());
    drop(store);
    let store = Store::open(&path)?;
    let r = roots(&store.db)?.remove(0);
    assert!(r.interrupted);
    assert_eq!(r.state, "pending");
    store.db.execute_batch("PRAGMA user_version=999")?;
    drop(store);
    assert!(Store::open(&path).is_err());
    let db = Connection::open(&path)?;
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
        999
    );
    Ok(())
}
#[test]
fn scope_parity_unicode_links_filters_and_lossless_names() -> Result<()> {
    let mut f = Fixture::new()?;
    let child = f.root.join("树".repeat(160)).join("🧮".repeat(60));
    fs::create_dir_all(&child)?;
    assert!(f.store.add(&f.root).is_err());
    assert!(f.store.add(&child).is_err());
    let first = f.root.join("A%_[雪].TXT");
    fs::write(&first, b"abc")?;
    fs::hard_link(&first, child.join(first.file_name().unwrap()))?;
    fs::write(child.join("Exact.txt"), "x")?;
    let odd = OsString::from_wide(&[0xd800, 65, 0xdc00]);
    assert_eq!(component(native(&odd))?, odd);
    fs::write(child.join(&odd), "odd")?;
    f.scan()?;
    for (term, glob) in [
        ("", false),
        ("A%_[", false),
        ("Exact.txt", true),
        ("exa*", true),
        ("*雪*.*", true),
        ("a%_[雪].???", true),
        ("�", false),
    ] {
        let mut q = f.query(term);
        q.options.wildcard = glob;
        for case in [false, true] {
            q.options.case_sensitive = case;
            compare(&f, &q)?;
        }
    }
    let mut q = f.query("");
    q.options.directories = Some(true);
    assert_eq!(compare(&f, &q)?.items.len(), 2);
    let t = fs::metadata(&first)?.modified()?;
    q.options = SearchOptions {
        strategy: Strategy::Index,
        extension: Some(".Txt".into()),
        min_size: Some(3),
        max_size: Some(3),
        after: Some(t),
        before: Some(t),
        directories: Some(false),
        ..Default::default()
    };
    let hits = compare(&f, &q)?;
    assert_eq!(hits.items.len(), 2);
    assert_eq!(hits.items[0].identity, hits.items[1].identity);
    q.scope = SearchScope::Directory(child);
    assert_eq!(compare(&f, &q)?.items.len(), 1);
    Ok(())
}
#[test]
fn cancellation_preserves_generation_and_falls_back() -> Result<()> {
    let mut f = Fixture::new()?;
    fs::write(f.root.join("original"), [])?;
    f.scan()?;
    let reader = Connection::open(&f.store.path)?;
    reader.execute_batch("BEGIN")?;
    let old = roots(&reader)?.remove(0);
    for n in 0..520 {
        File::create(f.root.join(n.to_string()))?;
    }
    assert!(f.store.scan(&old, false, |n, _| n < 512).is_err());
    assert_eq!(f.current()?.generation, old.generation);
    assert_eq!(f.current()?.state, "cancelled");
    let mut q = f.query("");
    assert!(run(&f.provider(), &q).is_err());
    q.options.strategy = Strategy::Automatic;
    assert_eq!(run(&f.provider(), &q)?.items.len(), 521);
    f.scan()?;
    assert_eq!(roots(&reader)?[0].files, 1);
    drop(reader);
    f.store.reclaim(|| false)?;
    assert_eq!(
        f.store
            .db
            .query_row("SELECT count(*) FROM entries", [], |r| r.get::<_, i64>(0))?,
        521
    );
    fs::rename(&f.root, f.dir.path().join("offline"))?;
    assert!(f.scan().is_err());
    assert_eq!(f.current()?.state, "unavailable");
    assert_eq!(f.current()?.files, 521);
    Ok(())
}
#[test]
fn large_batches_roll_back_and_keep_native_ids_across_buffer_refills() -> Result<()> {
    let mut f = Fixture::new()?;
    fs::write(f.root.join("original"), b"before")?;
    f.scan()?;
    let old = f.current()?;
    let checkpoint = (BATCH + SCAN_BATCH) as u64;
    for i in 0..checkpoint + 32 {
        fs::write(f.root.join(format!("雪-{i:05}.txt")), i.to_le_bytes())?;
    }
    // Cancel during the larger transaction. Only the first checkpoint
    // should survive. Then cancel after that larger transaction commits.
    for (stop_at, expected) in [(checkpoint, BATCH as u64), (checkpoint + 32, checkpoint)] {
        let err = f
            .store
            .scan(&old, false, |files, _| files < stop_at)
            .unwrap_err();
        assert!(cancelled(err.as_ref()));
        let current = f.current()?;
        assert_eq!(current.state, "cancelled");
        assert_eq!((current.generation, current.files), (old.generation, 1));
        let pending: i64 = f.store.db.query_row(
            "SELECT count(*) FROM entries WHERE scan_id != ?",
            [old.generation],
            |r| r.get(0),
        )?;
        assert_eq!(u64::try_from(pending)?, expected);
        f.store.reclaim(|| false)?;
    }
    f.scan()?;
    let hits = compare(&f, &f.query("雪-"))?;
    assert_eq!(hits.items.len() as u64, checkpoint + 32);
    for hit in hits.items.iter().step_by(113) {
        assert_eq!(hit.identity, Some(identity(&hit.id.0)?));
        crate::check_hit(hit)?;
    }
    Ok(())
}

#[test]
fn changed_directory_identity_and_junction_are_not_followed() -> Result<()> {
    let mut f = Fixture::new()?;
    let child = f.root.join("child");
    let external = f.dir.path().join("outside");
    fs::create_dir(&child)?;
    let expected = identity(&child)?;
    fs::rename(&child, &external)?;
    fs::write(external.join("sentinel"), b"private")?;
    fs::create_dir(&child)?;
    let error = listing::Directory::open(&child, expected)
        .err()
        .ok_or("Stale directory accepted")?;
    assert!(error.to_string().contains("child"));
    let junction = f.root.join("junction");
    let status = std::process::Command::new("cmd")
        .current_dir(&f.root)
        .args(["/d", "/c", "mklink", "/J", "junction", r"..\outside"])
        .status()?;
    assert!(status.success());
    assert!(listing::Directory::open(&junction, identity(&junction)?).is_err());
    f.scan()?;
    let hits = compare(&f, &f.query(""))?;
    assert_eq!(hits.items.len(), 2);
    let link = hits
        .items
        .iter()
        .find(|item| item.id.0 == junction)
        .ok_or("Missing junction")?;
    assert_eq!(link.kind, EntryKind::DirectoryLink);
    assert_eq!(link.identity, Some(identity(&junction)?));
    fs::remove_dir(&junction)?;
    assert_eq!(fs::read(external.join("sentinel"))?, b"private");
    Ok(())
}
#[test]
fn incremental_batch_rejects_equal_metadata_replacement() -> Result<()> {
    let mut f = Fixture::new()?;
    let p = f.root.join("item");
    fs::write(&p, "one")?;
    f.scan()?;
    let before = compare(&f, &f.query("item"))?.items.remove(0);
    fs::rename(&p, f.dir.path().join("old"))?;
    fs::write(&p, "two")?;
    File::options()
        .write(true)
        .open(&p)?
        .set_modified(before.modified.unwrap())?;
    assert!(crate::check_hit(&before).is_err());
    assert!(
        f.store
            .reconcile(&f.current()?, vec!["item".into(), "item".into()])?
    );
    let current = compare(&f, &f.query("item"))?.items.remove(0);
    crate::check_hit(&current)?;
    fs::remove_file(&p)?;
    assert!(f.store.reconcile(&f.current()?, vec!["item".into()])?);
    assert_eq!(f.current()?.files, 0);
    Ok(())
}
#[test]
fn corrupt_database_is_preserved_and_rebuildable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db/files.db");
    fs::create_dir(dir.path().join("db"))?;
    fs::write(&path, [42; 512])?;
    assert!(Store::open(&path).is_err());
    assert_eq!(fs::read(&path)?, [42; 512]);
    fs::rename(&path, dir.path().join("preserved.db"))?;
    Store::open(&path)?;
    Ok(())
}
#[test]
fn disk_full_and_read_only_preserve_publication() -> Result<()> {
    let mut f = Fixture::new()?;
    f.scan()?;
    let old = f.current()?;
    let pages = f
        .store
        .db
        .query_row("PRAGMA page_count", [], |r| r.get::<_, i64>(0))?;
    f.store.db.pragma_update(None, "max_page_count", pages)?;
    for i in 0..80 {
        File::create(f.root.join(format!("{i}{}", "x".repeat(120))))?;
    }
    let err = f.scan().unwrap_err();
    assert!(err.to_string().contains("full"), "{err}");
    assert_eq!(f.current()?.generation, old.generation);
    f.store.db.execute_batch("PRAGMA query_only=ON")?;
    assert!(f.scan().is_err());
    assert_eq!(f.current()?.generation, old.generation);
    Ok(())
}
mod scale;
