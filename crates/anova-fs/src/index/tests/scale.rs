use super::*;
fn pct(mut v: Vec<f64>) -> [f64; 3] {
    v.sort_by(f64::total_cmp);
    [50, 95, 99].map(|n| v[(n * v.len()).div_ceil(100) - 1])
}
fn ms(t: Duration) -> f64 {
    t.as_secs_f64() * 1000.
}
#[test]
#[ignore = "Creates up to one million real files on the temporary volume"]
fn real_scale() -> Result<()> {
    let n = std::env::var("ANOVA_INDEX_FILES")?.parse::<usize>()?;
    assert!([100, 1000, 10000, 100000, 500000, 1000000].contains(&n));
    let mut f = Fixture::new()?;
    println!(
        "real NTFS {n} files + {} folders · sqlite {}",
        n.div_ceil(1000),
        rusqlite::version()
    );
    std::thread::scope(|scope| {
        for lane in 0..8 {
            let root = &f.root;
            scope.spawn(move || {
                for i in (lane..n.div_ceil(1000)).step_by(8) {
                    let dir = root.join(format!("d{i:04}"));
                    fs::create_dir(&dir).unwrap();
                    for k in i * 1000..n.min(i * 1000 + 1000) {
                        File::create_new(dir.join(format!("invoice-{k:07}.csv"))).unwrap();
                    }
                }
            });
        }
    });
    let start = Instant::now();
    f.scan()?;
    let duration = start.elapsed();
    let path = f.store.path.clone();
    assert_eq!(f.current()?.files, n as u64);
    f.store
        .db
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    println!(
        "initial_ms {:.3} files_per_second {:.1} db_bytes {}",
        ms(duration),
        n as f64 / duration.as_secs_f64(),
        fs::metadata(&path)?.len()
    );
    let provider = f.provider();
    let recursive = crate::recursive::Recursive;
    for exact in [true, false] {
        let mut indexed = vec![];
        let mut live = vec![];
        let mut index_first = vec![];
        let mut live_first = vec![];
        for i in 0usize..25 {
            let key = (i * 77773 + n / 2) % n;
            let mut q = f.query(&if exact {
                format!("invoice-{key:07}.csv")
            } else {
                format!("{key:07}")
            });
            q.options.wildcard = exact;
            let start = Instant::now();
            let a = run(&provider, &q)?;
            indexed.push(ms(start.elapsed()));
            index_first.push(ms(a.first.ok_or("Missing indexed result")? - start));
            let start = Instant::now();
            let b = run(&recursive, &q)?;
            live.push(ms(start.elapsed()));
            live_first.push(ms(b.first.ok_or("Missing recursive result")? - start));
            assert_eq!(a.items, b.items);
            assert_eq!(a.items.len(), 1);
        }
        println!(
            "exact={exact} n=25 p50/p95/p99 ms index {:.3?} first {:.3?} recursive {:.3?} first {:.3?}",
            pct(indexed),
            pct(index_first),
            pct(live),
            pct(live_first)
        );
    }
    let start = Instant::now();
    fs::write(f.root.join("added"), "test")?;
    assert!(f.store.reconcile(&f.current()?, vec!["added".into()])?);
    println!("incremental_apply_ms {:.3}", ms(start.elapsed()));
    assert_eq!(run(&provider, &f.query("added"))?.items.len(), 1);
    println!(
        "incremental_apply_plus_substring_ms {:.3}",
        ms(start.elapsed())
    );
    let start = Instant::now();
    f.scan()?;
    println!("rebuild_ms {:.3}", ms(start.elapsed()));
    let cancel_after = 1024.min(n as u64 / 2);
    let mut cancelled_at = None;
    let result = f.store.scan(&f.current()?, false, |n, _| {
        if n > cancel_after {
            cancelled_at = Some(Instant::now());
            false
        } else {
            true
        }
    });
    assert!(result.is_err());
    println!(
        "cancel_ms {:.3}",
        ms(cancelled_at.ok_or("No cancellation")?.elapsed())
    );
    drop(f.store);
    let start = Instant::now();
    let store = Store::open(&path)?;
    println!("reopen_ms {:.3}", ms(start.elapsed()));
    assert_eq!(roots(&store.db)?[0].files, n as u64 + 1);
    drop(store);
    f.dir.close()?;
    Ok(())
}
#[test]
#[ignore = "Synthetic FTS5 storage and latency comparison"]
fn synthetic_trigram() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("probe.db");
    let db = Connection::open(&path)?;
    db.execute_batch(
        "CREATE TABLE names(value TEXT);
        WITH RECURSIVE i(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM i WHERE n<99999)
        INSERT INTO names SELECT printf('invoice-%07d.csv',n) FROM i;
        CREATE INDEX idx ON names(value)",
    )?;
    let base = fs::metadata(&path)?.len();
    let start = Instant::now();
    db.execute_batch("CREATE VIRTUAL TABLE tri USING fts5(value,content='names',content_rowid='rowid',tokenize='trigram');
        INSERT INTO tri(tri) VALUES('rebuild')")?;
    println!(
        "synthetic n=100000 base={base} with_fts={} fts_build_ms={:.3}",
        fs::metadata(&path)?.len(),
        ms(start.elapsed())
    );
    for sql in [
        "SELECT count(*) FROM names WHERE instr(value,?)>0",
        "SELECT count(*) FROM tri WHERE tri MATCH ?",
    ] {
        let mut timings = vec![];
        for i in 0..100 {
            let needle = format!("{i:04}5");
            let t = Instant::now();
            let hits = db.query_row(sql, [needle], |r| r.get::<_, i64>(0))?;
            timings.push(ms(t.elapsed()));
            assert!(hits > 0);
        }
        println!("{sql} {:.3?}", pct(timings))
    }
    let f = Fixture::new()?;
    for (term, ext, glob) in [
        ("foo", None, true),
        ("foo*", None, true),
        ("foo", None, false),
        ("", Some("txt"), false),
    ] {
        let mut q = f.query(term);
        q.options.extension = ext.map(str::to_owned);
        q.options.wildcard = glob;
        let (sql, args) = super::super::query::sql(&q);
        let plan = f.store.db.query_row(
            &format!("EXPLAIN QUERY PLAN {sql}"),
            rusqlite::params_from_iter(
                ["1", "1"]
                    .into_iter()
                    .chain(args.iter().map(String::as_str)),
            ),
            |r| r.get::<_, String>(3),
        )?;
        println!("{sql} -> {plan}");
    }
    Ok(())
}
