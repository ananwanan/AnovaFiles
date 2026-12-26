// Appended to index/tests/scale.rs in two disposable source snapshots.
#[test]
#[ignore = "Read-only comparison against the fixture supplied by paired.py"]
fn paired_scan() -> Result<()> {
    println!("revision {}", env!("ANOVA_PROBE_REVISION"));
    let root = PathBuf::from(std::env::var_os("ANOVA_PAIRED_ROOT").ok_or("Missing root")?);
    let tools = crate::tools::Job::default();
    let start = Instant::now();
    let rows = tools.usage(vec![root.clone()])?;
    let usage = ms(start.elapsed());
    let job = &tools.metrics;
    let get = |n: &std::sync::atomic::AtomicU64| n.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        (rows.len(), rows[0].dirs, rows[0].files, rows[0].size),
        (100101, 100, 100000, 135012972)
    );
    assert_eq!((get(&job.skipped), get(&job.failed)), (0, 0));
    let mut digest = blake3::Hasher::new();
    for row in &rows {
        assert!(row.info.is_some() && row.allocated.is_some());
        digest.update(format!("{row:?}\n").as_bytes());
    }
    drop(rows);
    let tmp = tempfile::tempdir()?;
    let db = tmp.path().join("database/index.db");
    let mut store = Store::open(&db)?;
    store.add(&root)?;
    let mut measure = || -> Result<f64> {
        let root = roots(&store.db)?.remove(0);
        let start = Instant::now();
        store.scan(&root, false, |_, _| true)?;
        let time = ms(start.elapsed());
        let current = roots(&store.db)?.remove(0);
        assert_eq!((current.files, current.dirs), (100000, 100));
        assert_eq!(current.state, "ready");
        let mut stmt = store.db.prepare("SELECT parent,native,attributes,bytes,modified,created,volume,object FROM entries WHERE root=? AND scan_id=? ORDER BY id")?;
        let mut items = stmt.query(params![current.id, current.generation])?;
        let mut n = 0;
        while let Some(row) = items.next()? {
            for i in 0..8 {
                digest.update(format!("{:?}\n", row.get_ref(i)?).as_bytes());
            }
            n += 1;
        }
        assert_eq!(n, 100100);
        Ok(time)
    };
    let initial = measure()?;
    let rebuild = measure()?;
    println!(
        "PAIR {usage:.3} {:.3} {:.3} {initial:.3} {rebuild:.3} {}",
        get(&job.enumeration_us) as f64 / 1000.,
        get(&job.aggregation_us) as f64 / 1000.,
        digest.finalize().to_hex()
    );
    Ok(())
}
