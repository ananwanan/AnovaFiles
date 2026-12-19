#![cfg(windows)]
use anova_fs::tools::*;
use std::fs;
#[test]
fn round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("数据 1");
    fs::write(&p, b"abc").unwrap();
    let mut j = Job {
        algorithms: [true; 6],
        ..Default::default()
    };
    let rows = j.checksums(vec![p.clone()], false).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.digest.as_str()).collect::<Vec<_>>(),
        [
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "352441c2",
            "900150983cd24fb0d6963f7d28e17f72",
            "a9993e364706816aba3e25717850c26c9cd0d89d",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
            "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
        ]
    );
    j.argument = tmp.path().join("manifest").to_str().unwrap().into();
    j.export(&rows).unwrap();
    assert!(j.export(&rows).is_err());
    j.algorithms[1..].fill(false);
    assert_eq!(j.checksums(vec![], true).unwrap().len(), 6);
    assert_eq!(
        j.checksums(vec![], true).unwrap()[0].detail,
        "SHA256 Matched"
    );
    fs::write(p, []).unwrap();
    assert_eq!(
        j.checksums(vec![], true).unwrap()[0].detail,
        "SHA256 Mismatched"
    );
}
#[test]
fn independent_copies() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path();
    let a = p.join("a");
    let b = p.join("b");
    fs::write(&a, vec![1; 300000]).unwrap();
    fs::hard_link(&a, p.join("alias")).unwrap();
    fs::copy(&a, &b).unwrap();
    fs::write(p.join("c"), vec![2; 300000]).unwrap();
    let j = Job::default();
    let rows = j.duplicates(vec![p.into(), a.clone()]).unwrap();
    assert_eq!(rows.iter().filter(|r| r.group == 1).count(), 2);
    assert_eq!(rows.len(), 3);
    let i = rows.iter().position(|r| r.path == b).unwrap();
    fs::write(a, b"changed").unwrap();
    assert!(j.recycle_one(&rows, i).is_err());
    assert!(b.exists());
}
#[test]
fn totals() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let sub = root.join("sub");
    fs::create_dir(&sub).unwrap();
    let p = sub.join("data");
    fs::write(&p, vec![7; 65536]).unwrap();
    fs::hard_link(&p, root.join("link")).unwrap();
    let j = Job::default();
    let rows = j.usage(vec![root.into(), sub.clone()]).unwrap();
    assert_eq!((rows[0].size, rows[0].files, rows[0].dirs), (131072, 2, 1));
    assert_eq!(rows[0].allocated, rows[1].allocated);
    assert_eq!(j.view(&rows, Some(&sub), false, "data").unwrap().len(), 1);
    j.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(j.scan(vec![root.into()]).is_err());
}
#[test]
#[ignore = "release workload"]
fn advanced_scale() {
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("data");
    let mut j = Job {
        algorithms: [true, false, false, false, false, false],
        ..Default::default()
    };
    for size in [0, 4096, 1048576, 104857600, 1073741824] {
        let file = fs::File::create(&p).unwrap();
        file.set_len(size).unwrap();
        drop(file);
        for multi in [false, true] {
            j.algorithms[1..].fill(multi);
            let now = Instant::now();
            let rows = j.checksums(vec![p.clone()], false).unwrap();
            assert!(!rows[0].digest.is_empty());
            println!("{size} multi={multi} {:?}", now.elapsed())
        }
    }
    fs::remove_file(&p).unwrap();
    for i in 0..1000 {
        fs::write(tmp.path().join(i.to_string()), (i % 100u32).to_le_bytes()).unwrap()
    }
    for mode in 0..3 {
        let now = Instant::now();
        let roots = vec![tmp.path().into()];
        let rows = match mode {
            0 => j.usage(roots),
            1 => j.duplicates(roots),
            _ => j.checksums(roots, false),
        }
        .unwrap();
        println!("1000 mode={mode} rows={} {:?}", rows.len(), now.elapsed());
        if mode == 0 {
            for n in [100, 1000, 10000, 100000] {
                let mut data = vec![rows[1].clone(); n];
                for (i, r) in data.iter_mut().enumerate() {
                    r.size = (i * 7919 % n) as u64
                }
                let now = Instant::now();
                let sorted = j.view(&data, None, false, "").unwrap();
                assert_eq!(sorted.len(), n);
                println!("sort {n} {:?}", now.elapsed());
            }
        }
    }
}

#[test]
fn manifest_boundaries() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    fs::create_dir(&root).unwrap();
    let sentinel = temp.path().join("sentinel");
    fs::write(&sentinel, b"abc").unwrap();
    let manifest = root.join("list");
    let j = Job {
        argument: manifest.to_str().unwrap().into(),
        algorithms: [false, true, false, false, false, false],
        ..Default::default()
    };
    fs::write(
        &manifest,
        "\u{feff}352441C2 *../sentinel\r\n352441c2  missing\ninvalid",
    )
    .unwrap();
    let rows = j.checksums(vec![], true).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r.info.is_none()));
    fs::write(&manifest, "352441C2 *x\n352441c2  x").unwrap();
    assert!(j.checksums(vec![], true).is_err());
    assert_eq!(fs::read(sentinel).unwrap(), b"abc");
}

#[test]
fn marked_cleanup_preflight() {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        fs::write(tmp.path().join(name), b"same").unwrap()
    }
    let j = Job::default();
    let rows = j.duplicates(vec![tmp.path().into()]).unwrap();
    for mode in ["Keep first", "Keep oldest", "Keep newest", "Invert"] {
        let marked = j.mark(&rows, mode, 0).unwrap();
        assert_eq!(j.recycle_marked(&marked, false).unwrap(), 2);
        assert_eq!(marked.iter().filter(|r| !r.marked).count(), 1);
    }
    let mut unsafe_plan = rows;
    for r in &mut unsafe_plan {
        r.marked = true
    }
    assert!(j.recycle_marked(&unsafe_plan, false).is_err());
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 3);
}
