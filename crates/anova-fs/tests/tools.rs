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
    j.export(&rows[..1]).unwrap();
    assert!(j.export(&rows).is_err());
    j.algorithms[1..].fill(false);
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
