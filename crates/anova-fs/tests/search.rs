use anova_core::search::*;
use anova_fs::{recursive::Recursive, search::Lane};
use std::{fs, io, path::Path};
fn run(
    root: &Path,
    pattern: &str,
    options: SearchOptions,
    recursive: bool,
) -> Result<SearchSummary, SearchError> {
    let (mut lane, rx) = Lane::spawn(Recursive).unwrap();
    lane.submit(SearchQuery {
        scope: if recursive {
            SearchScope::Tree(root.into())
        } else {
            SearchScope::Directory(root.into())
        },
        pattern: pattern.into(),
        options,
    })
    .unwrap();
    loop {
        if let (_, SearchEvent::Finished(r)) = rx.recv_blocking().unwrap() {
            return r;
        }
    }
}
#[test]
fn boundaries() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let count = |p: &str, o, r| run(root, p, o, r).unwrap().progress.matched;
    assert_eq!(count("", Default::default(), true), 0);
    let path = root.join("long".repeat(40)).join("long".repeat(40));
    fs::create_dir_all(&path)?;
    let file = path.join("例A🐈.TXT");
    fs::write(&file, "abc")?;
    let t = fs::metadata(&file)?.modified()?;
    assert_eq!(count("a🐈", Default::default(), false), 0);
    assert_eq!(count("a🐈", Default::default(), true), 1);
    assert_eq!(
        count(
            "a🐈",
            SearchOptions {
                case_sensitive: true,
                ..Default::default()
            },
            true
        ),
        0
    );
    assert_eq!(
        count(
            "*a?.t*t",
            SearchOptions {
                wildcard: true,
                extension: Some(".txt".into()),
                min_size: Some(3),
                max_size: Some(3),
                after: Some(t),
                before: Some(t),
                directories: Some(false),
                ..Default::default()
            },
            true
        ),
        1
    );
    assert_eq!(
        count(
            "",
            SearchOptions {
                directories: Some(true),
                ..Default::default()
            },
            true
        ),
        2
    );
    assert_eq!(
        count(
            "",
            SearchOptions {
                max_size: Some(2),
                ..Default::default()
            },
            true
        ),
        0
    );
    fs::remove_file(file)?;
    assert_eq!(count("a🐈", Default::default(), true), 0);
    assert!(run(&root.join("missing"), "", Default::default(), true).is_err());
    Ok(())
}
#[cfg(windows)]
#[test]
fn cycle_and_hidden() -> io::Result<()> {
    use std::process::Command;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let link = root.join("cycle");
    assert!(
        Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(root)
            .status()?
            .success()
    );
    let hidden = root.join("private");
    fs::create_dir(&hidden)?;
    fs::write(hidden.join("sample"), [])?;
    assert!(
        Command::new("attrib")
            .arg("+h")
            .arg(&hidden)
            .status()?
            .success()
    );
    let result = run(root, "sample", Default::default(), true).unwrap();
    assert_eq!(
        (
            result.progress.matched,
            result.progress.errors,
            result.progress.scanned
        ),
        (0, 0, 2)
    );
    assert!(run(&link, "", Default::default(), true).is_err());
    assert_eq!(
        run(
            root,
            "sample",
            SearchOptions {
                hidden: true,
                ..Default::default()
            },
            true
        )
        .unwrap()
        .progress
        .matched,
        1
    );
    fs::remove_dir(link)?;
    Ok(())
}
#[cfg(windows)]
#[test]
fn denied_directory_reports_permission_error() -> io::Result<()> {
    use std::process::Command;
    let identity = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()?;
    assert!(identity.status.success());
    let text = String::from_utf8_lossy(&identity.stdout);
    let sid = text.trim().rsplit('"').nth(1).unwrap();
    assert!(sid.starts_with("S-1-"));
    let root = tempfile::tempdir()?;
    let folder = root.path().join("denied");
    fs::create_dir(&folder)?;
    let directory = || {
        let mut command = Command::new("icacls");
        command.arg(&folder);
        command
    };
    assert!(
        directory()
            .args(["/deny", &format!("*{sid}:(RD)")])
            .output()?
            .status
            .success()
    );
    let error = run(root.path(), "", Default::default(), true)
        .unwrap()
        .first_error;
    assert!(
        directory()
            .args(["/remove:d", &format!("*{sid}")])
            .output()?
            .status
            .success()
    );
    assert_eq!(
        error.unwrap().source.kind(),
        io::ErrorKind::PermissionDenied
    );
    Ok(())
}

#[test]
#[ignore = "Run via docs/validation/m7/bench.py"]
fn measure_search() -> io::Result<()> {
    use std::time::Instant;
    let root = std::path::PathBuf::from(std::env::var_os("M7_ROOT").unwrap());
    let count: usize = std::env::var("M7_COUNT").unwrap().parse().unwrap();
    let empty = tempfile::tempdir()?;
    let (mut lane, rx) = Lane::spawn(Recursive)?;
    let query = |path: &Path| SearchQuery {
        scope: SearchScope::Tree(path.into()),
        pattern: "hit".into(),
        options: Default::default(),
    };
    println!("M7 begin");
    let start = Instant::now();
    let id = lane.submit(query(&root))?;
    let mut first = None;
    let mut hits = vec![];
    loop {
        let (key, event) = rx.recv_blocking().unwrap();
        assert_eq!(key, id);
        match event {
            SearchEvent::Batch(batch, _) => {
                if !batch.is_empty() {
                    first.get_or_insert(start.elapsed());
                }
                hits.extend(batch)
            }
            SearchEvent::Finished(r) => {
                let seconds = start.elapsed().as_secs_f64();
                let result = r.unwrap();
                assert!(!result.truncated && result.first_error.is_none());
                assert_eq!(result.progress.scanned, count as u64);
                assert_eq!(hits.len(), count / 25);
                println!(
                    "M7 full {} {} {} {} {}",
                    first.unwrap().as_secs_f64() * 1000.,
                    seconds * 1000.,
                    count as f64 / seconds,
                    hits.len(),
                    result.progress.bytes
                );
                break;
            }
        }
    }
    drop(hits);
    for cycle in 0..500 {
        let id = lane.submit(query(&root))?;
        loop {
            let (key, event) = rx.recv_blocking().unwrap();
            if key == id && matches!(event,SearchEvent::Batch(v,_) if !v.is_empty()) {
                break;
            }
        }
        if [0, 49, 499].contains(&cycle) {
            println!("M7 cycle {}", cycle + 1);
        }
    }
    let cancelled = Instant::now();
    lane.cancel();
    let last = lane.submit(query(empty.path()))?;
    loop {
        let (key, event) = rx.recv_blocking().unwrap();
        if key == last && matches!(event, SearchEvent::Finished(Ok(_))) {
            break;
        }
    }
    println!("M7 cancel {}", cancelled.elapsed().as_secs_f64() * 1000.);
    std::thread::sleep(std::time::Duration::from_millis(80));
    Ok(())
}
