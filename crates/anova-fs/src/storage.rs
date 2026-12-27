use anova_core::*;
use async_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    thread,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};
const LIMIT: usize = 8 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
struct Disk {
    version: u32,
    light: bool,
    #[serde(default)]
    preview: bool,
    #[serde(default)]
    preview_width: u16,
    active: usize,
    tabs: Vec<Page>,
}
#[derive(Serialize, Deserialize)]
struct Page {
    side: usize,
    ratio: f32,
    panes: Vec<Browser>,
}
#[derive(Serialize, Deserialize)]
struct Browser {
    paths: Vec<Vec<u16>>,
    cursor: usize,
    column: u8,
    descending: bool,
    hidden: bool,
    #[serde(default)]
    grid: bool,
    query: String,
}
const COLUMNS: [SortColumn; 4] = [
    SortColumn::Name,
    SortColumn::Modified,
    SortColumn::Kind,
    SortColumn::Size,
];
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid session")
}
impl Disk {
    fn encode(s: Session) -> Self {
        Self {
            version: 1,
            light: s.light,
            preview: s.preview,
            preview_width: s.preview_width,
            active: s.active,
            tabs: s
                .tabs
                .into_iter()
                .map(|t| Page {
                    side: t.side,
                    ratio: t.ratio,
                    panes: t
                        .panes
                        .into_iter()
                        .map(|p| {
                            let (paths, cursor) = p.history.entries();
                            Browser {
                                paths: paths
                                    .iter()
                                    .map(|l| l.0.as_os_str().encode_wide().collect())
                                    .collect(),
                                cursor,
                                column: p.options.sort.column as u8,
                                descending: p.options.sort.descending,
                                hidden: p.options.show_hidden,
                                grid: p.options.grid,
                                query: p.options.query,
                            }
                        })
                        .collect(),
                })
                .collect(),
        }
    }
    fn decode(self) -> io::Result<Session> {
        if self.version != 1 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        if self.tabs.len() > 100 || self.active >= self.tabs.len() {
            return Err(invalid());
        }
        let mut tabs = vec![];
        for page in self.tabs {
            if page.panes.len() > 2
                || page.side >= page.panes.len()
                || !(0.0..=1.0).contains(&page.ratio)
            {
                return Err(invalid());
            }
            let mut panes = vec![];
            for b in page.panes {
                if b.paths.len() > 32 || b.query.len() > 32768 {
                    return Err(invalid());
                }
                let mut entries = vec![];
                for path in b.paths {
                    if path.len() > 32767 || path.contains(&0) {
                        return Err(invalid());
                    }
                    entries.push(
                        crate::address_path(OsString::from_wide(&path).into())
                            .map_err(|_| invalid())?,
                    );
                }
                panes.push(SavedPane {
                    history: NavigationHistory::restore(entries, b.cursor).ok_or_else(invalid)?,
                    options: ViewOptions {
                        query: b.query,
                        show_hidden: b.hidden,
                        grid: b.grid,
                        sort: SortState {
                            column: *COLUMNS.get(b.column as usize).ok_or_else(invalid)?,
                            descending: b.descending,
                        },
                    },
                })
            }
            tabs.push(SavedTab {
                panes,
                ratio: page.ratio,
                side: page.side,
            })
        }
        Ok(Session {
            tabs,
            light: self.light,
            preview: self.preview,
            preview_width: self.preview_width,
            active: self.active,
        })
    }
}
pub(crate) fn read_bytes(path: &Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let f = match File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if f.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    f.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(bytes))
}

pub(crate) fn publish(
    path: &Path,
    bytes: &[u8],
    previous: Option<&[u8]>,
    wait: impl FnMut(std::time::Duration),
) -> io::Result<()> {
    publish_checked(path, bytes, previous, wait, File::sync_all)
}

fn publish_checked(
    path: &Path,
    bytes: &[u8],
    previous: Option<&[u8]>,
    mut wait: impl FnMut(std::time::Duration),
    sync: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<()> {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
    };
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    sync(tmp.as_file())?;
    let Some(previous) = previous else {
        return tmp.persist_noclobber(path).map(|_| ()).map_err(|e| e.error);
    };
    let verify = || -> io::Result<()> {
        if read_bytes(path, previous.len())?.as_deref() == Some(previous) {
            Ok(())
        } else {
            Err(io::Error::other(
                "Profile changed outside this instance. Preserve changes and restart",
            ))
        }
    };
    // Windows can reject replacement while an observer reads history,
    // even with FILE_SHARE_DELETE. Retry the same flushed file on the
    // background worker for at most 63 ms of requested sleep.
    for delay in [1, 2, 4, 8, 16, 32] {
        verify()?;
        match tmp.persist(path) {
            Ok(_) => return Ok(()),
            Err(failure) => {
                if !matches!(
                    failure.error.raw_os_error().map(|code| code as u32),
                    Some(ERROR_ACCESS_DENIED | ERROR_LOCK_VIOLATION | ERROR_SHARING_VIOLATION)
                ) {
                    return Err(failure.error);
                }
                tmp = failure.file;
                wait(std::time::Duration::from_millis(delay));
            }
        }
    }
    verify()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn decode(bytes: &[u8]) -> io::Result<Session> {
    serde_json::from_slice::<Disk>(bytes)
        .map_err(|_| invalid())?
        .decode()
}

fn save(path: &Path, state: Session, previous: &mut Option<Vec<u8>>) -> io::Result<()> {
    let disk = Disk::encode(state);
    let data = serde_json::to_vec(&disk)?;
    if data.len() > LIMIT {
        return Err(invalid());
    }
    // Do not commit a state the next launch would reject.
    disk.decode()?;
    if previous.as_deref() == Some(&data) {
        return Ok(());
    }
    publish(path, &data, previous.as_deref(), thread::sleep)?;
    *previous = Some(data);
    Ok(())
}
pub struct Store {
    pub initial: Receiver<io::Result<Option<Session>>>,
    pub changes: Sender<Session>,
    pub errors: Receiver<io::Error>,
}
pub struct Flush(Sender<Session>, thread::JoinHandle<()>);
impl Flush {
    pub fn finish(self) {
        self.0.close();
        if self.1.join().is_err() {
            eprintln!("Session writer stopped unexpectedly")
        }
    }
}
static PORTABLE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Set before starting any workers. Never fall back to the installed profile
/// when a portable executable cannot resolve its own location.
pub fn use_portable_profile() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let folder = exe
        .parent()
        .filter(|p| p.is_absolute())
        .ok_or_else(invalid)?;
    PORTABLE
        .set(folder.join("Data"))
        .map_err(|_| io::Error::other("Portable profile already set"))
}

pub(crate) fn data_directory() -> Option<PathBuf> {
    if let Some(path) = PORTABLE.get() {
        return Some(path.clone());
    }
    if let Some(path) = std::env::var_os("ANOVA_DATA_DIR") {
        return Some(PathBuf::from(path)).filter(|p| p.is_absolute());
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("AnovaFiles"))
}
fn session_lease(root: &Path) -> io::Result<File> {
    fs::create_dir_all(root)?;
    let lease = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(root.join("session.lock"))?;
    if lease.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(invalid());
    }
    Ok(lease)
}

pub fn start() -> io::Result<(Store, Flush)> {
    start_in(data_directory())
}

fn start_in(root: Option<PathBuf>) -> io::Result<(Store, Flush)> {
    let (load, initial) = async_channel::bounded(1);
    let (changes, saves) = async_channel::bounded(1);
    let (report, errors) = async_channel::bounded(1);
    let task = thread::Builder::new()
        .name("anova-session".into())
        .spawn(move || {
            let Some(root) = root else {
                let _ = load.try_send(Err(io::Error::other("LOCALAPPDATA unavailable")));
                return;
            };
            // Acquire before reading the baseline and hold through the final
            // flush. A second instance can restore but never take over with
            // a stale in-memory session, even after the writer exits.
            let lease = session_lease(&root);
            if lease.is_err() {
                saves.close();
            }
            let path = root.join("session.json");
            let mut previous = match read_bytes(&path, LIMIT) {
                Ok(bytes) => bytes,
                Err(error) => {
                    let _ = load.try_send(Err(error));
                    return;
                }
            };
            let result = previous.as_deref().map(decode).transpose();
            let writable = result.is_ok();
            if load.try_send(result).is_err() || !writable {
                return;
            }
            let _lease = match lease {
                Ok(file) => file,
                Err(e) => {
                    let _ = report.try_send(io::Error::new(
                        e.kind(),
                        format!("Read-only session. Close the other instance or check profile access and restart. {e}"),
                    ));
                    return;
                }
            };
            while let Ok(mut state) = saves.recv_blocking() {
                thread::sleep(std::time::Duration::from_millis(90));
                if let Ok(newer) = saves.try_recv() {
                    state = newer
                }
                if let Err(e) = save(&path, state, &mut previous) {
                    eprintln!("Session save failed: {e}");
                    let _ = report.force_send(e);
                }
            }
        })?;
    Ok((
        Store {
            initial,
            changes: changes.clone(),
            errors,
        },
        Flush(changes, task),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Session {
        let mut pane = SavedPane::default();
        let mut path = PathBuf::from(r"D:\資料");
        path.push(OsString::from_wide(&[0xd888, 65]));
        pane.history.commit(Navigation::Open(Location(path)));
        pane.history
            .commit(Navigation::Open(Location(r"D:\other".into())));
        pane.history.commit(Navigation::Back);
        pane.options.sort.column = SortColumn::Kind;
        pane.options.query = "中文".into();
        pane.options.show_hidden = true;
        pane.options.grid = true;
        Session {
            tabs: vec![
                SavedTab {
                    side: 1,
                    ratio: 0.37,
                    panes: vec![SavedPane::default(), pane]
                };
                100
            ],
            light: true,
            preview: false,
            preview_width: 0,
            active: 88,
        }
    }
    #[test]
    fn second_instance_restores_read_only_until_restart() -> io::Result<()> {
        const CHILD: &str = "ANOVA_TEST_READ_ONLY_SESSION";
        if std::env::var_os(CHILD).is_some() {
            let root = data_directory().unwrap();
            assert!(root.starts_with(std::env::temp_dir()));
            assert_eq!(fs::read(root.join("fixture"))?, b"session contention");
            let (reader, close) = start()?;
            assert!(reader.initial.recv_blocking().unwrap()? == Some(example()));
            assert!(reader.changes.try_send(example()).is_err());
            close.finish();
            let warning = reader.errors.recv_blocking().unwrap();
            assert!(warning.to_string().contains("Read-only session"));
            return Ok(());
        }

        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let path = root.join("session.json");
        fs::write(root.join("fixture"), b"session contention")?;
        let original = serde_json::to_vec(&Disk::encode(example()))?;
        fs::write(&path, &original)?;
        let (writer, close) = start_in(Some(root.into()))?;
        assert!(writer.initial.recv_blocking().unwrap()? == Some(example()));
        let status = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "storage::tests::second_instance_restores_read_only_until_restart",
            ])
            .env(CHILD, "1")
            .env("ANOVA_DATA_DIR", root)
            .status()?;
        assert!(status.success());
        assert_eq!(fs::read(&path)?, original);
        let mut changed = example();
        changed.active = 7;
        writer.changes.try_send(changed.clone()).unwrap();
        close.finish();
        assert!(decode(&fs::read(&path)?)? == changed);

        let (next, close) = start_in(Some(root.into()))?;
        assert!(next.initial.recv_blocking().unwrap()? == Some(changed));
        next.changes.try_send(example()).unwrap();
        close.finish();
        assert!(decode(&fs::read(&path)?)? == example());
        tmp.close()
    }

    #[test]
    fn native_roundtrip_and_interrupted_stage() -> io::Result<()> {
        let d = tempfile::tempdir()?;
        let p = d.path().join("session.json");
        let mut prior = None;
        save(&p, example(), &mut prior)?;
        let mut changed = example();
        changed.active = 9;
        save(&p, changed.clone(), &mut prior)?;
        fs::write(d.path().join(".tmp-partial"), b"{")?;
        assert!(decode(&fs::read(&p)?)? == changed);
        fs::write(&p, b"{")?;
        assert!(decode(&fs::read(&p)?).is_err());
        assert!(save(&p, example(), &mut prior).is_err());
        assert_eq!(fs::read(&p)?, b"{");
        Ok(())
    }
    #[test]
    fn outgoing_session_must_be_readable_and_new_destination_must_be_free() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let p = root.path().join("session.json");
        let mut prior = None;
        fs::write(&p, b"another writer")?;
        assert!(save(&p, example(), &mut prior).is_err());
        assert_eq!(fs::read(&p)?, b"another writer");
        let mut invalid = example();
        invalid.tabs[0].panes[1].options.query = "x".repeat(32769);
        let target = root.path().join("other.json");
        assert!(save(&target, invalid, &mut prior).is_err());
        assert!(!target.exists());
        Ok(())
    }
    #[test]
    fn disk_full_denied_and_changed_during_publication_preserve_the_winner() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let p = root.path().join("session.json");
        fs::write(&p, b"old")?;
        for code in [112, 5] {
            let result = publish_checked(
                &p,
                b"new",
                Some(b"old"),
                |_| {},
                |_| Err(io::Error::from_raw_os_error(code)),
            );
            assert_eq!(result.unwrap_err().raw_os_error(), Some(code));
            assert_eq!(fs::read(&p)?, b"old");
            assert_eq!(fs::read_dir(root.path())?.count(), 1);
        }
        let result = publish_checked(
            &p,
            b"new",
            Some(b"old"),
            |_| {},
            |file| {
                file.sync_all()?;
                fs::write(&p, b"changed")
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&p)?, b"changed");
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn old_session_defaults_and_preview_roundtrip() {
        let mut example = example();
        example.preview = true;
        example.preview_width = 438;
        let mut disk = serde_json::to_value(Disk::encode(example.clone())).unwrap();
        assert!(
            serde_json::from_value::<Disk>(disk.clone())
                .unwrap()
                .decode()
                .unwrap()
                == example
        );
        let obj = disk.as_object_mut().unwrap();
        obj.remove("preview");
        obj.remove("preview_width");
        let old = serde_json::from_value::<Disk>(disk)
            .unwrap()
            .decode()
            .unwrap();
        assert!(!old.preview);
        assert_eq!(old.preview_width, 0);
    }
    #[test]
    fn rejects_future_versions_and_invalid_indices() {
        let mut disk = Disk::encode(example());
        disk.version += 1;
        assert!(matches!(disk.decode(),Err(e) if e.kind()==io::ErrorKind::Unsupported));
        let mut disk = Disk::encode(example());
        disk.tabs[0].side = 2;
        assert!(disk.decode().is_err());
        let mut disk = Disk::encode(example());
        disk.tabs[0].panes[0].cursor = 4;
        assert!(disk.decode().is_err());
    }
}
