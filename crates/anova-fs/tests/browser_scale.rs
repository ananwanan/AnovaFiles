#![cfg(windows)]
//! See docs/validation/m10/browse.py. One growing, flat NTFS fixture.
use anova_core::{Location, RequestId};
use anova_fs::{Event, Work, Worker};
use std::{fs, time::Instant};

#[test]
fn interactive_preview_is_bounded_and_refresh_skips_it() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let preview = 4 * anova_fs::BATCH_SIZE;
    for i in 0..preview + 5 {
        fs::File::create_new(temp.path().join(format!("row-{i:05}.txt")))?;
    }
    let (mut worker, rx) = Worker::lane(false)?;
    let mut seq = RequestId::default();
    for refreshing in [false, true] {
        let id = seq.advance();
        worker.submit(
            id,
            Work::Browse {
                location: Location(temp.path().to_owned()),
                options: Default::default(),
                refreshing,
            },
        );
        let mut streamed = 0;
        loop {
            match rx.recv_blocking()?.for_request(id) {
                Some(Event::Batch(rows)) => streamed += rows.len(),
                Some(Event::Failed(error)) => return Err(error.into()),
                Some(Event::Complete { entries, view, .. }) => {
                    assert_eq!(streamed, if refreshing { 0 } else { preview });
                    assert_eq!(entries.len(), preview + 5);
                    assert_eq!(view.indexes.len(), preview + 5);
                    assert_eq!(view.entries.len(), preview + 5);
                    break;
                }
                _ => {}
            }
        }
    }
    drop(worker);
    temp.close()?;
    Ok(())
}

#[test]
#[ignore = "Creates up to one million real files"]
fn browser_scale() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let folder = temp.path().join("Data");
    let empty = temp.path().join("Empty");
    fs::create_dir(&folder)?;
    fs::create_dir(&empty)?;
    let (mut worker, rx) = Worker::lane(false)?;
    let mut seq = RequestId::default();
    let mut previous = 0;
    let max = std::env::var("ANOVA_BROWSE_MAX")?.parse::<usize>()?;
    let sizes = [100, 1_000, 10_000, 100_000, 500_000, 1_000_000];
    assert!(sizes.contains(&max));
    for n in sizes.into_iter().take_while(|n| *n <= max) {
        let start = Instant::now();
        std::thread::scope(|s| {
            for lane in 0..8 {
                let dir = &folder;
                s.spawn(move || {
                    for i in (previous + lane..n).step_by(8) {
                        fs::File::create_new(dir.join(format!("Entry-{i:07}.txt"))).unwrap();
                    }
                });
            }
        });
        previous = n;
        println!(
            "fixture {n} added_ms {:.2}",
            start.elapsed().as_secs_f64() * 1e3
        );
        for trial in 0..3 {
            let mut batch = 0;
            let mut first = None;
            let mut enumeration = None;
            let now = Instant::now();
            let id = seq.advance();
            let open = || Work::Open(Location(folder.clone()), Default::default());
            worker.submit(id, open());
            loop {
                match rx.recv_blocking()?.for_request(id) {
                    Some(Event::Batch(entries)) => {
                        first.get_or_insert_with(|| now.elapsed());
                        assert!(entries.len() <= anova_fs::BATCH_SIZE);
                        batch += entries.len();
                        if batch == n {
                            enumeration = Some(now.elapsed())
                        }
                    }
                    Some(Event::Failed(e)) => return Err(e.into()),
                    Some(Event::Complete {
                        entries,
                        view,
                        warnings,
                        ..
                    }) => {
                        let done = now.elapsed().as_secs_f64() * 1e3;
                        assert_eq!(
                            (
                                entries.len(),
                                view.entries.len(),
                                view.indexes.len(),
                                warnings.count,
                                batch
                            ),
                            (n, n, n, 0, n)
                        );
                        assert!(view.entries.windows(2).all(|p| p[0].name < p[1].name));
                        println!(
                            "NTFS {n} trial {trial} first_ms {:.3} enum_ms {:.3} complete_ms {done:.3}",
                            first.unwrap().as_secs_f64() * 1e3,
                            enumeration.unwrap().as_secs_f64() * 1e3
                        );
                        break;
                    }
                    _ => {}
                }
            }
            let switch = Instant::now();
            let switch_id = seq.advance();
            worker.submit(
                switch_id,
                Work::Open(Location(empty.clone()), Default::default()),
            );
            loop {
                match rx.recv_blocking()?.for_request(switch_id) {
                    Some(Event::Complete { view, .. }) => {
                        assert!(view.entries.is_empty());
                        println!("switch_ms {:.3}", switch.elapsed().as_secs_f64() * 1e3);
                        break;
                    }
                    Some(Event::Failed(e)) => return Err(e.into()),
                    _ => {}
                }
            }
            let old = seq.advance();
            worker.submit(old, open());
            loop {
                match rx.recv_blocking()?.for_request(old) {
                    Some(Event::Batch(_)) => break,
                    Some(Event::Failed(e)) => return Err(e.into()),
                    _ => {}
                }
            }
            let cancel = Instant::now();
            let next = seq.advance();
            worker.submit(
                next,
                Work::Open(Location(empty.clone()), Default::default()),
            );
            loop {
                match rx.recv_blocking()?.for_request(next) {
                    Some(Event::Complete { view, .. }) => {
                        assert!(view.entries.is_empty());
                        println!("supersede_ms {:.3}", cancel.elapsed().as_secs_f64() * 1e3);
                        break;
                    }
                    Some(Event::Batch(_)) => panic!("Obsolete batch reached new location"),
                    Some(Event::Failed(e)) => return Err(e.into()),
                    _ => {}
                }
            }
        }
        if n == max
            && let Some(driver) = std::env::var_os("ANOVA_BROWSE_DESKTOP")
        {
            let result = std::process::Command::new(driver)
                .args([
                    "-B",
                    "-u",
                    "docs/validation/m10/frames.py",
                    "--attempts",
                    "1",
                    "--seconds",
                    "20",
                    "--root",
                ])
                .arg(&folder)
                .status()?;
            assert!(result.success());
        }
    }
    drop(worker);
    temp.close()?;
    println!("Cleaned owned fixture");
    Ok(())
}
