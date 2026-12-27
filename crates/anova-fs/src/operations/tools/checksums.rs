use super::*;

fn cell(value: &str) -> String {
    let danger = value.trim_start().starts_with(['=', '+', '-', '@'])
        || value.starts_with(['\t', '\r', '\n']);
    format!(
        "\"{}{}\"",
        if danger { "'" } else { "" },
        value.replace('"', "\"\"")
    )
}

impl Job {
    pub(super) fn hash(
        &self,
        r: &Row,
        a: [bool; 6],
        duplicate: bool,
    ) -> io::Result<Vec<(usize, String)>> {
        let start = std::time::Instant::now();
        let mut f = source(r)?;
        if duplicate {
            native::require_unnamed(&f)?;
        }
        let mut sha = sha2::Sha256::new();
        let mut crc = crc32fast::Hasher::new();
        let mut md = md5::Md5::new();
        let mut one = sha1::Sha1::new();
        let mut big = sha2::Sha512::new();
        let mut b = blake3::Hasher::new();
        let mut buf = vec![0; 262144];
        let mut total = 0u64;
        loop {
            self.check()?;
            let n = match f.read(&mut buf) {
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            if n == 0 {
                break;
            }
            self.metrics
                .hashed_bytes
                .fetch_add(n as u64, Ordering::Relaxed);
            let bytes = &buf[..n];
            total = total.saturating_add(n as u64);
            if total.is_multiple_of(8388608) {
                self.report(format!("Hashing {} bytes • {}", total, r.path.display()))
            }
            if a[0] {
                sha.update(bytes)
            }
            if a[1] {
                crc.update(bytes)
            }
            if a[2] {
                md.update(bytes)
            }
            if a[3] {
                one.update(bytes)
            }
            if a[4] {
                big.update(bytes)
            }
            if a[5] {
                b.update(bytes);
            }
        }
        check_stamp(&f, r)?;
        check_stamp(&open(&r.path, Mode::Inspect)?, r)?;
        if total != r.size {
            return Err(invalid("Changed length"));
        }
        let mut out = vec![];
        if a[0] {
            out.push((0, format!("{:x}", sha.finalize())))
        }
        if a[1] {
            out.push((1, format!("{:08x}", crc.finalize())))
        }
        if a[2] {
            out.push((2, format!("{:x}", md.finalize())))
        }
        if a[3] {
            out.push((3, format!("{:x}", one.finalize())))
        }
        if a[4] {
            out.push((4, format!("{:x}", big.finalize())))
        }
        if a[5] {
            out.push((5, b.finalize().to_hex().to_string()))
        }
        self.metrics.hashed.fetch_add(1, Ordering::Relaxed);
        self.metrics
            .hashing_us
            .fetch_add(elapsed(start), Ordering::Relaxed);
        Ok(out)
    }
    pub fn checksums(&self, roots: Vec<PathBuf>, manifest: bool) -> io::Result<Vec<Row>> {
        let rows = self.checksum_rows(roots, manifest)?;
        self.check()?;
        Ok(rows)
    }

    // Interactive jobs retain finished rows and explicitly mark the discovered
    // remainder. The strict API above still rejects an incomplete batch.
    pub fn checksum_rows(&self, roots: Vec<PathBuf>, manifest: bool) -> io::Result<Vec<Row>> {
        let mut out = vec![];
        let mut expectations = BTreeMap::new();
        let selected = self
            .algorithms
            .iter()
            .position(|x| *x)
            .ok_or_else(|| invalid("Select an algorithm"))?;
        let verify = manifest || !self.argument.is_empty();
        if verify && self.algorithms.iter().filter(|x| **x).count() != 1 {
            return Err(invalid("Choose one verification algorithm"));
        }
        let mut _manifest_chain = Vec::new();
        let roots = if manifest {
            let p = Path::new(&self.argument);
            let parent = p
                .parent()
                .ok_or_else(|| invalid("Use absolute manifest path"))?;
            _manifest_chain = native::tool_parents(parent)?;
            let file = open(p, Mode::Source)?;
            let before = stamp(&file)?;
            if before.length > 8388608 {
                return Err(invalid("Manifest exceeds 8 MiB"));
            }
            let mut buffer = Vec::new();
            let mut reader = (&file).take(8388609);
            let mut chunk = [0; 32768];
            loop {
                self.check()?;
                let n = reader.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..n]);
            }
            if before != stamp(&file)? || before.length != buffer.len() as u64 {
                return Err(invalid("Changed manifest"));
            }
            let text =
                std::str::from_utf8(&buffer).map_err(|_| invalid("Manifest must be UTF-8"))?;
            let mut first_lines = BTreeMap::new();
            for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
                self.check()?;
                if i >= 100_000 {
                    return Err(invalid("Manifest exceeds 100,000 lines"));
                }
                let (name, alg, hex) = match manifest_entry(line, selected) {
                    Ok(entry) => entry,
                    Err(reason) => {
                        out.push(Row::error(p.into(), format!("Line {}: {reason}", i + 1)));
                        continue;
                    }
                };
                let path = parent.join(name);
                if let Some(previous) = first_lines.insert((path.clone(), alg), i + 1) {
                    return Err(invalid(&format!(
                        "Duplicate {} on lines {previous} and {}: {}",
                        ALGORITHMS[alg].0,
                        i + 1,
                        path.display()
                    )));
                }
                expectations
                    .entry(path)
                    .or_insert_with(BTreeMap::new)
                    .insert(alg, hex);
            }
            if expectations.is_empty() && out.is_empty() {
                return Err(invalid("Empty manifest"));
            }
            expectations.keys().cloned().collect()
        } else {
            if verify && !valid(&self.argument, selected) {
                return Err(invalid("Invalid expected checksum"));
            }
            roots
        };
        let rows = if manifest {
            let mut v = vec![];
            for p in roots {
                if self.cancel.load(Ordering::Relaxed) {
                    let mut row = Row::error(p, "");
                    row.state = ResultState::Cancelled;
                    row.detail = "Cancelled before metadata".into();
                    out.push(row);
                    continue;
                }
                match open(&p, Mode::Inspect).and_then(|f| stamp(&f)) {
                    Ok(s) if !s.directory => {
                        let mut r = Row::error(p, "");
                        r.state = ResultState::Pending;
                        r.info = Some(s);
                        r.incomplete = 0;
                        r.size = s.length;
                        v.push(r)
                    }
                    Ok(_) => out.push(Row::error(p, "Directory")),
                    Err(e) => out.push(Row::failure(p, e)),
                }
            }
            v
        } else {
            self.walk(roots, true, false)?
        };
        let total = rows
            .iter()
            .filter(|r| !r.directory() && r.info.is_some())
            .count();
        let bytes = rows.iter().map(|r| u128::from(r.size)).sum::<u128>();
        if manifest {
            self.metrics
                .discovered_files
                .store(total as u64, Ordering::Relaxed);
            self.metrics
                .logical_bytes
                .store(bytes.try_into().unwrap_or(u64::MAX), Ordering::Relaxed);
        }
        if total.saturating_mul(self.algorithms.iter().filter(|x| **x).count()) > 1_000_000 {
            return Err(invalid(
                "More than one million digest rows. Reduce scope or algorithm count.",
            ));
        }
        let mut processed = 0;
        for mut r in rows {
            if r.directory() {
                continue;
            }
            if r.info.is_none() {
                out.push(r);
                continue;
            }
            if self.cancel.load(Ordering::Relaxed) {
                r.state = ResultState::Cancelled;
                r.detail = "Cancelled before hashing".into();
                out.push(r);
                continue;
            }
            if processed % 64 == 0 {
                r.state = ResultState::Calculating;
                let stage = if verify { "Verifying" } else { "Calculating" };
                self.batch(
                    format!(
                        "{stage} {processed}/{total} files • {} / {bytes} B • {}",
                        self.metrics.hashed_bytes.load(Ordering::Relaxed),
                        r.path.display()
                    ),
                    std::slice::from_ref(&r),
                )
            }
            processed += 1;
            let mut a = self.algorithms;
            let entries = expectations.get(&r.path);
            if let Some(map) = entries {
                a = std::array::from_fn(|i| map.contains_key(&i))
            }
            r.state = ResultState::Calculating;
            match self.hash(&r, a, false) {
                Ok(values) => {
                    for (index, digest) in values {
                        let expected = entries
                            .and_then(|m| m.get(&index))
                            .unwrap_or(&self.argument);
                        let mut row = r.clone();
                        row.state = if !verify {
                            ResultState::Completed
                        } else if digest.eq_ignore_ascii_case(expected) {
                            ResultState::Matched
                        } else {
                            ResultState::Mismatched
                        };
                        row.detail = format!("{} {:?}", ALGORITHMS[index].0, row.state);
                        row.digest = digest;
                        out.push(row)
                    }
                }
                Err(e) => out.push(Row::failure(r.path, e)),
            }
        }
        Ok(out)
    }
    pub fn export(&self, rows: &[Row]) -> io::Result<()> {
        self.export_checked(rows, None)
    }
    pub fn existing_output(&self) -> io::Result<Option<FileStamp>> {
        let path = Path::new(&self.argument);
        validate_components(path)?;
        native::local(path)?;
        match open(path, Mode::Inspect).and_then(|f| stamp(&f)) {
            Ok(info) if info.directory => Err(invalid("Choose a file, not a directory")),
            Ok(info) => Ok(Some(info)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub fn export_checked(&self, rows: &[Row], approved: Option<FileStamp>) -> io::Result<()> {
        if rows.is_empty() {
            return Err(invalid("No rows to export"));
        }
        let p = Path::new(&self.argument);
        use super::super::mutation::{Parent, name, temporary_name};
        let pins = Parent::pin(p)?;
        let parent = p.parent().ok_or_else(|| invalid("Missing parent"))?;
        let root = pins.root()?;
        let leaf = name(p)?;
        let tmp = temporary_name()?;
        let stage = parent.join(&tmp);
        let ticket =
            self.recovery
                .begin(crate::RecoveryAction::Export, None, Some(p), Some(&stage))?;
        let file = native::relative(root, &tmp, Mode::Stage)?;
        let mut published = false;
        let mut commit = || {
            native::publish(&file, root, leaf)?;
            published = true;
            io::Result::Ok(())
        };
        let result = (|| {
            self.write_report(rows, p, parent, &file)?;
            let Some(expected) = approved else {
                return commit();
            };
            let original = native::relative(root, leaf, Mode::Rename)?;
            native::exact_name(&original, leaf)?;
            if stamp(&original)? != expected || expected.directory {
                return Err(invalid("Destination changed since confirmation"));
            }
            if original.metadata()?.permissions().readonly() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Read-only report",
                ));
            }
            let spare = format!(".anova-export-{}", tmp.trim_start_matches(".anova-"));
            let backup = parent.join(&spare);
            ticket.backup(p, &backup)?;
            self.check()?;
            native::publish(&original, root, &spare)?;
            if let Err(e) = commit() {
                native::publish(&original, root, leaf).map_err(|err| {
                    ticket.retain();
                    io::Error::other(format!(
                        "{e}. Restore failed: {err}. Original in {}",
                        backup.display()
                    ))
                })?;
                return Err(e);
            }
            native::discard(&original).map_err(|e| {
                ticket.retain();
                io::Error::other(format!(
                    "Published. Previous file in {}: {e}",
                    backup.display()
                ))
            })
        })();
        // Once the rename commits, this handle owns the published report.
        if !published
            && let Err(ref primary) = result
            && let Err(e) = native::discard(&file)
        {
            ticket.retain();
            return Err(io::Error::other(format!(
                "{primary}. Could not remove report stage {}: {e}",
                stage.display()
            )));
        }
        result
    }

    fn write_report(&self, rows: &[Row], p: &Path, parent: &Path, mut f: &File) -> io::Result<()> {
        let suffix = p.extension().unwrap_or_default().to_ascii_lowercase();
        let ext = suffix.to_str().unwrap_or("");
        if ext == "csv" {
            writeln!(
                f,
                "Path,Logical,Allocated,Status,Digest,Group,State,Links,Members,Reclaimable,Direct,Files,Folders,Modified"
            )?
        }
        if ext == "json" {
            write!(f, "[")?
        }
        for (i, r) in rows.iter().enumerate() {
            self.check()?;
            let path = r.path.to_str().ok_or_else(|| invalid("Non Unicode path"))?;
            if i.is_multiple_of(512) {
                self.report(format!("Exporting {i}/{}", rows.len()))
            }
            match ext {
                "csv" => writeln!(
                    f,
                    "{},{},{},{},{},{},{:?},{},{},{},{},{},{},{}",
                    cell(path),
                    r.size,
                    r.allocated.map(|x| x.to_string()).unwrap_or_default(),
                    cell(&r.detail),
                    cell(&r.digest),
                    r.group,
                    r.state,
                    r.links,
                    r.members,
                    r.savings.map(|n| n.to_string()).unwrap_or_default(),
                    r.direct,
                    r.files,
                    r.dirs,
                    r.info.map(|s| s.modified.to_string()).unwrap_or_default()
                )?,
                "json" => {
                    if i > 0 {
                        write!(f, ",")?
                    }
                    serde_json::to_writer(
                        &mut f,
                        &serde_json::json!({"path":path,"logical":r.size,"allocated":r.allocated,"state":format!("{:?}",r.state),"unavailable":r.incomplete,"direct":r.direct,"files":r.files,"folders":r.dirs,"links":r.links,"modified":r.info.map(|s|s.modified),"members":r.members,"savings":r.savings,"status":r.detail,"digest":r.digest,"group":r.group}),
                    )?
                }
                _ => {
                    let name = r
                        .path
                        .strip_prefix(parent)
                        .ok()
                        .and_then(|x| x.to_str())
                        .ok_or_else(|| invalid("Save manifest above input files"))?;
                    if !matches!(r.state, ResultState::Completed | ResultState::Matched)
                        || r.digest.is_empty()
                        || r.group != 0
                        || name.contains(['\r', '\n'])
                    {
                        return Err(invalid("Requires successful checksums"));
                    }
                    writeln!(
                        f,
                        "{} ({}) = {}",
                        r.detail.split_whitespace().next().unwrap_or_default(),
                        name,
                        r.digest
                    )?
                }
            }
        }
        if ext == "json" {
            write!(f, "]")?
        }
        if !matches!(ext, "csv" | "json") && (rows.len() > 100_000 || f.metadata()?.len() > 8388608)
        {
            return Err(invalid(
                "Manifest exceeds import limits. Choose CSV or JSON.",
            ));
        }
        f.flush()?;
        self.check()?;
        f.sync_all()?;
        self.check()?;
        Ok(())
    }
}

#[test]
fn file_changed_or_replaced_after_discovery_cannot_match() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("source");
    fs::write(&path, b"123")?;
    let job = Job::default();
    let row = job.scan(vec![path.clone()])?.remove(0);
    fs::write(&path, b"longer")?;
    assert!(job.hash(&row, [true; 6], false).is_err());
    fs::rename(&path, dir.path().join("old"))?;
    fs::write(&path, b"123")?;
    assert!(job.hash(&row, [true; 6], false).is_err());
    Ok(())
}
