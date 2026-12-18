use anova_fs::archive::{ProbeError::*, probe_zip};
use std::io::Cursor;

const ZIP: &[u8] = include_bytes!("../../../docs/validation/m8/catalog.zip");

#[test]
fn catalog_preserves_duplicates_unicode_and_order() {
    let rows = probe_zip(Cursor::new(ZIP), || false).unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].raw_name, rows[1].raw_name);
    assert_eq!(rows[1].ordinal, 1);
    assert_eq!((rows[1].method, rows[1].expanded), (8, 2));
    assert!(rows[2].utf8);
    assert_eq!(&*rows[2].raw_name, "雪/京.txt".as_bytes());
    assert_eq!(&*rows[3].raw_name, b"empty/");
    let mut empty = [0; 22];
    empty[..4].copy_from_slice(b"PK\x05\x06");
    assert!(probe_zip(Cursor::new(empty), || false).unwrap().is_empty());
}

#[test]
fn reject_truncation_corrupt_headers_and_unsupported_modes() {
    for n in 0..ZIP.len() {
        assert!(probe_zip(Cursor::new(&ZIP[..n]), || false).is_err());
    }
    let start = ZIP.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let end = ZIP.len() - 29;
    for at in [start, start + 28, start + 42, end + 16] {
        let mut bytes = ZIP.to_vec();
        bytes[at] = 255;
        bytes[at + 1] = 255;
        assert!(matches!(
            probe_zip(Cursor::new(&bytes), || false),
            Err(Invalid(_))
        ));
    }
    for at in [start + 8, start + 34, end + 4] {
        let mut bytes = ZIP.to_vec();
        bytes[at] = 1;
        assert!(matches!(
            probe_zip(Cursor::new(&bytes), || false),
            Err(Unsupported(_))
        ));
    }
    let mut bytes = ZIP.to_vec();
    bytes[end + 8..end + 12].copy_from_slice(&[1, 128, 1, 128]);
    assert!(matches!(
        probe_zip(Cursor::new(&bytes), || false),
        Err(Limit(_))
    ));
    bytes[end + 8..end + 12].fill(255);
    assert!(matches!(
        probe_zip(Cursor::new(&bytes), || false),
        Err(Unsupported("ZIP64"))
    ));
}

#[test]
fn cancellation_drops_partial_catalog() {
    for stop in 1..=6 {
        let mut calls = 0;
        assert!(matches!(
            probe_zip(Cursor::new(ZIP), || {
                calls += 1;
                calls == stop
            }),
            Err(Cancelled)
        ));
    }
}

#[test]
fn replacement_and_removal_invalidate_snapshot() {
    use anova_fs::archive::Snapshot;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("test.zip");
    std::fs::write(&path, ZIP).unwrap();
    let s = Snapshot::open(&path, || false).unwrap();
    s.validate().unwrap();
    std::fs::rename(&path, tmp.path().join("old.zip")).unwrap();
    assert!(matches!(s.validate(), Err(SourceUnavailable(_))));
    std::fs::write(&path, ZIP).unwrap();
    assert!(matches!(s.validate(), Err(SourceChanged)));
}

#[test]
fn path_budget() {
    let at = ZIP.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    for (name, pass) in [
        (vec![65; 4096], true),
        (vec![65; 4097], false),
        ("x/".repeat(127).into_bytes(), true),
        ("x/".repeat(128).into_bytes(), false),
    ] {
        let mut bytes = ZIP.to_vec();
        let len = name.len();
        bytes[at + 28..at + 30].copy_from_slice(&(len as u16).to_le_bytes());
        bytes.splice(at + 46..at + 56, name);
        let pos = bytes.len() - 29 + 12;
        bytes[pos..pos + 4].copy_from_slice(&((pos - 12 - at) as u32).to_le_bytes());
        assert_eq!(probe_zip(Cursor::new(bytes), || false).is_ok(), pass);
    }
}
