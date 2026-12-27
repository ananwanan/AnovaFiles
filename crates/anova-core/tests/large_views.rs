//! Release benchmark for the actual projection, sort, filter and selection code.
use anova_core::{EntryId, EntryKind, FileEntry, SelectionState, SortColumn, ViewOptions};
use std::{hint::black_box, path::Path, sync::Arc, time::Instant};

#[test]
#[ignore = "Six synthetic projection sizes up to one million entries"]
fn large_views() {
    for n in [100, 1_000, 10_000, 100_000, 500_000, 1_000_000] {
        let entries = (0..n)
            .map(|i| {
                let index = (i * 77773_u64) % n;
                let name = format!("Record {index:07} 雪.txt");
                Arc::new(FileEntry {
                    identity: None,
                    id: EntryId(Path::new("Folder").join(&name)),
                    name: name.into(),
                    kind: EntryKind::File,
                    size: Some(index),
                    modified: None,
                    hidden: false,
                })
            })
            .collect::<Vec<_>>();
        let mut options = ViewOptions::default();
        let mut times = [const { Vec::new() }; 5];
        for _ in 0..5 {
            for (k, (column, query)) in [
                (SortColumn::Name, ""),
                (SortColumn::Size, ""),
                (SortColumn::Name, "7 雪"),
            ]
            .into_iter()
            .enumerate()
            {
                options.sort.column = column;
                options.query = query.into();
                let start = Instant::now();
                let view = options.project(&entries, || false).unwrap();
                times[k].push(start.elapsed().as_secs_f64() * 1000.);
                let len = view.entries.len();
                assert_eq!(len as u64, if k == 2 { n / 10 } else { n });
                assert!(view.entries.windows(2).all(|w| w[0].size < w[1].size));
                if k == 0 {
                    let mut selection = SelectionState::default();
                    let start = Instant::now();
                    selection.select_projection(black_box(&view));
                    times[3].push(start.elapsed().as_secs_f64() * 1000.);
                    assert_eq!(selection.count(), len);
                    let start = Instant::now();
                    selection.range(
                        &view.entries[..len / 2],
                        view.entries[len / 2 - 1].clone(),
                        false,
                    );
                    times[4].push(start.elapsed().as_secs_f64() * 1000.);
                    assert_eq!(selection.count(), len / 2);
                }
            }
        }
        for (label, mut v) in ["name", "size", "filter", "select_all", "range"]
            .into_iter()
            .zip(times)
        {
            v.sort_by(f64::total_cmp);
            println!(
                "synthetic {n} {label} n=5 median_ms={:.6} max_ms={:.6}",
                v[2], v[4]
            );
        }
    }
}
